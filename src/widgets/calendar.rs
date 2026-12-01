use std::collections::HashSet;

use anyhow::{anyhow, bail, Context, Result};
use chrono::offset::LocalResult;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use ical::parser::ical::component::IcalEvent;
use ical::property::Property;
use serde_json::{json, Value};

use super::{read_limited, FetchCtx};

pub const MAX_BYTES: usize = 10 * 1024 * 1024;
/// Obergrenze der Perioden, die für eine Wiederholungsregel durchlaufen werden.
const MAX_PERIODS: i64 = 20_000;
/// Obergrenze der Termine, die eine Monatsübersicht an das Display sendet.
const MAX_MONTH_EVENTS: usize = 500;
const PALETTE: &[&str] = &[
    "#7dd3fc", "#fca5a5", "#86efac", "#fcd34d", "#c4b5fd", "#f9a8d4", "#fdba74", "#5eead4",
];

pub fn parse_urls(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Zeitraum der Monatsübersicht: sechs Wochen ab dem Montag vor dem Monatsersten.
fn month_window(now: DateTime<Utc>, tz: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    let today = now.with_timezone(&tz).date_naive();
    let first = today.with_day(1).unwrap_or(today);
    let monday = first - Duration::days(first.weekday().num_days_from_monday() as i64);
    let start = resolve(monday.and_time(NaiveTime::MIN), Zone::Floating, tz);
    (start, start + Duration::days(42))
}

/// Woher ein Kalender kommt: von einer iCal-Adresse oder aus einem verbundenen Konto.
enum Source {
    Url(String),
    Account { account: String, calendar: String, name: String },
}

/// Erst die iCal-Adressen, dann die Kalender aus Konten; die Reihenfolge bestimmt die Farbe.
fn sources(cfg: &Value) -> Vec<Source> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let mut list: Vec<Source> = parse_urls(cfg["urls"].as_str().unwrap_or("")).into_iter().map(Source::Url).collect();
    for item in cfg["sources"].as_array().map(Vec::as_slice).unwrap_or_default() {
        list.push(Source::Account {
            account: text(&item["account"]),
            calendar: text(&item["calendar"]),
            name: text(&item["name"]),
        });
    }
    list
}

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let sources = sources(cfg);
    if sources.is_empty() {
        bail!("Kein Kalender ausgewählt");
    }
    let tz = ctx.tz;
    let now = Utc::now();
    let (from, to, max_events) = if cfg["view"].as_str() == Some("month") {
        // Die Monatsübersicht braucht auch die vergangenen Tage des Monats.
        let (from, to) = month_window(now, tz);
        (from, to, MAX_MONTH_EVENTS)
    } else {
        let max_events = cfg["max_events"].as_i64().unwrap_or(8).clamp(1, 30) as usize;
        let days_ahead = cfg["days_ahead"].as_i64().unwrap_or(30).clamp(1, 365);
        (now, now + Duration::days(days_ahead), max_events)
    };

    let mut events: Vec<(Occurrence, usize, Option<String>)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let loaded = match source {
            Source::Url(url) => load(ctx, url, tz, from, to).await,
            Source::Account { account, calendar, name } => {
                crate::accounts::load_events(&ctx.pool, &ctx.http, account, calendar, tz, from, to)
                    .await
                    .map(|events| (Some(name.clone()).filter(|n| !n.is_empty()), events))
            }
        };
        match loaded {
            Ok((name, occurrences)) => {
                events.extend(occurrences.into_iter().map(|o| (o, index, name.clone())));
            }
            Err(e) => errors.push(format!("Kalender {}: {e:#}", index + 1)),
        }
    }
    if errors.len() == sources.len() {
        bail!(errors.join("; "));
    }

    events.sort_by(|a, b| a.0.start.cmp(&b.0.start).then_with(|| a.0.title.cmp(&b.0.title)));
    events.truncate(max_events);

    let list: Vec<Value> = events
        .into_iter()
        .map(|(o, index, calendar)| {
            json!({
                "title": o.title,
                "location": o.location,
                "start": o.start.to_rfc3339_opts(SecondsFormat::Secs, true),
                "end": o.end.to_rfc3339_opts(SecondsFormat::Secs, true),
                "all_day": o.all_day,
                "start_date": o.start_date.to_string(),
                "end_date": o.end_date.to_string(),
                "color": PALETTE[index % PALETTE.len()],
                "calendar": calendar,
            })
        })
        .collect();
    Ok(json!({ "events": list, "errors": errors }))
}

async fn load(
    ctx: &FetchCtx,
    url: &str,
    tz: Tz,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<(Option<String>, Vec<Occurrence>)> {
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    let bytes = read_limited(ctx.http.get(url).header("Accept", "text/calendar, */*"), MAX_BYTES).await?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    // Große Kalender zu parsen ist rechenintensiv und gehört nicht auf einen Async-Worker.
    tokio::task::spawn_blocking(move || parse_calendar(&text, tz, from, to))
        .await
        .context("Kalender-Verarbeitung abgebrochen")?
}

// ------------------------------------------------------------------ Modell

#[derive(Debug, Clone)]
pub struct Occurrence {
    pub title: String,
    pub location: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    /// Erster Tag in der Zeitzone des Termins.
    pub start_date: NaiveDate,
    /// Letzter Tag (einschließlich) in der Zeitzone des Termins.
    pub end_date: NaiveDate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Zone {
    Utc,
    Named(Tz),
    /// „Floating“: gilt in der globalen Zeitzone der Installation.
    Floating,
}

#[derive(Debug, Clone, Copy)]
struct EvTime {
    local: NaiveDateTime,
    zone: Zone,
    all_day: bool,
}

struct RawEvent {
    uid: String,
    title: String,
    location: String,
    start: EvTime,
    span: Duration,
    rrule: Option<String>,
    exdates: Vec<EvTime>,
    recurrence_id: Option<EvTime>,
    cancelled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    until: Option<DateTime<Utc>>,
    /// (Ordnungszahl, Wochentag); Ordnungszahl 0 bedeutet „jeder“.
    by_day: Vec<(i32, Weekday)>,
    by_month_day: Vec<i32>,
    by_month: Vec<u32>,
    by_set_pos: Vec<i32>,
    week_start: Weekday,
}

// ----------------------------------------------------------------- Parsen

/// Liest iCal-Text und liefert alle Termine, die im Fenster `from..=to` liegen
/// oder noch laufen. Wiederholungen werden aufgelöst.
pub fn parse_calendar(
    text: &str,
    tz: Tz,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<(Option<String>, Vec<Occurrence>)> {
    let mut name = None;
    let mut raw_events = Vec::new();
    let mut calendars = 0;
    for calendar in ical::IcalParser::new(text.as_bytes()) {
        let calendar = calendar.map_err(|e| anyhow!("Ungültige iCal-Daten: {e:?}"))?;
        calendars += 1;
        if name.is_none() {
            name = calendar
                .properties
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case("X-WR-CALNAME"))
                .and_then(|p| p.value.as_deref())
                .map(unescape)
                .filter(|n| !n.is_empty());
        }
        raw_events.extend(calendar.events.iter().filter_map(|e| read_event(e, tz)));
    }
    if calendars == 0 {
        bail!("Die Adresse liefert keine iCal-Daten");
    }

    // Einzeln geänderte Vorkommen einer Serie ersetzen das reguläre Vorkommen.
    let overrides: HashSet<(String, DateTime<Utc>)> = raw_events
        .iter()
        .filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), resolve(r.local, r.zone, tz))))
        .collect();

    let mut out = Vec::new();
    for event in &raw_events {
        if event.cancelled {
            continue;
        }
        let is_series = event.rrule.is_some() && event.recurrence_id.is_none();
        let rule = if is_series {
            event.rrule.as_deref().and_then(|r| parse_rule(r, &event.start, tz))
        } else {
            None
        };
        let starts = match &rule {
            Some(rule) => occurrences(event, rule, tz, to),
            None => vec![event.start.local],
        };
        let excluded: Vec<DateTime<Utc>> = event.exdates.iter().map(|x| resolve(x.local, x.zone, tz)).collect();

        for local in starts {
            let start = resolve(local, event.start.zone, tz);
            if is_series && (excluded.contains(&start) || overrides.contains(&(event.uid.clone(), start))) {
                continue;
            }
            let end_local = local + event.span;
            let end = resolve(end_local, event.start.zone, tz);
            let still_relevant = if end > start { end > from } else { start >= from };
            if !still_relevant || start > to {
                continue;
            }
            let end_date = if event.start.all_day {
                (end_local - Duration::seconds(1)).date().max(local.date())
            } else {
                end_local.date()
            };
            out.push(Occurrence {
                title: event.title.clone(),
                location: event.location.clone(),
                start,
                end,
                all_day: event.start.all_day,
                start_date: local.date(),
                end_date,
            });
        }
    }
    Ok((name, out))
}

fn read_event(event: &IcalEvent, tz: Tz) -> Option<RawEvent> {
    let mut uid = String::new();
    let mut title = String::new();
    let mut location = String::new();
    let mut start = None;
    let mut end = None;
    let mut duration = None;
    let mut rrule = None;
    let mut exdates = Vec::new();
    let mut recurrence_id = None;
    let mut cancelled = false;

    for prop in &event.properties {
        let Some(value) = prop.value.as_deref() else {
            continue;
        };
        let tzid = param(prop, "TZID");
        match prop.name.to_ascii_uppercase().as_str() {
            "UID" => uid = value.to_string(),
            "SUMMARY" => title = unescape(value),
            "LOCATION" => location = unescape(value),
            "DTSTART" => start = parse_time(value, tzid),
            "DTEND" => end = parse_time(value, tzid),
            "DURATION" => duration = parse_duration(value),
            "RRULE" => rrule = Some(value.to_string()),
            "EXDATE" => exdates.extend(value.split(',').filter_map(|v| parse_time(v, tzid))),
            "RECURRENCE-ID" => recurrence_id = parse_time(value, tzid),
            "STATUS" => cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }

    let start = start?;
    let span = match (end, duration) {
        (Some(end), _) => {
            let span = if end.zone == start.zone {
                end.local - start.local
            } else {
                resolve(end.local, end.zone, tz) - resolve(start.local, start.zone, tz)
            };
            span.max(Duration::zero())
        }
        (None, Some(duration)) => duration.max(Duration::zero()),
        (None, None) if start.all_day => Duration::days(1),
        (None, None) => Duration::zero(),
    };
    if title.is_empty() {
        title = "(Ohne Titel)".to_string();
    }
    Some(RawEvent {
        uid,
        title,
        location,
        start,
        span,
        rrule,
        exdates,
        recurrence_id,
        cancelled,
    })
}

pub(crate) fn param<'a>(prop: &'a Property, name: &str) -> Option<&'a str> {
    prop.params
        .as_ref()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, values)| values.first())
        .map(String::as_str)
}

pub(crate) fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push(' '),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out.trim().to_string()
}

/// Kalendertag eines iCal-Zeitwerts (z. B. die Fälligkeit einer Aufgabe) in der globalen Zeitzone.
pub(crate) fn date_of(value: &str, tzid: Option<&str>, tz: Tz) -> Option<NaiveDate> {
    let time = parse_time(value, tzid)?;
    if time.all_day {
        return Some(time.local.date());
    }
    Some(resolve(time.local, time.zone, tz).with_timezone(&tz).date_naive())
}

fn parse_time(value: &str, tzid: Option<&str>) -> Option<EvTime> {
    let value = value.trim();
    if value.len() == 8 {
        let date = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
        return Some(EvTime {
            local: date.and_time(NaiveTime::MIN),
            zone: Zone::Floating,
            all_day: true,
        });
    }
    let (body, is_utc) = match value.strip_suffix('Z') {
        Some(body) => (body, true),
        None => (value, false),
    };
    let local = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S").ok()?;
    let zone = if is_utc {
        Zone::Utc
    } else {
        tzid.and_then(resolve_tzid).map(Zone::Named).unwrap_or(Zone::Floating)
    };
    Some(EvTime {
        local,
        zone,
        all_day: false,
    })
}

/// Findet die IANA-Zeitzone zu einer TZID. Deckt auch Präfixe wie
/// `/freeassociation.sourceforge.net/Europe/Berlin` und gängige Windows-Namen ab.
fn resolve_tzid(tzid: &str) -> Option<Tz> {
    let tzid = tzid.trim().trim_matches('"');
    if let Ok(tz) = tzid.parse::<Tz>() {
        return Some(tz);
    }
    let parts: Vec<&str> = tzid.split('/').filter(|p| !p.is_empty()).collect();
    for skip in 1..parts.len() {
        if let Ok(tz) = parts[skip..].join("/").parse::<Tz>() {
            return Some(tz);
        }
    }
    let iana = match tzid {
        "W. Europe Standard Time" => "Europe/Berlin",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "Romance Standard Time" => "Europe/Paris",
        "GMT Standard Time" => "Europe/London",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "FLE Standard Time" => "Europe/Helsinki",
        "E. Europe Standard Time" => "Europe/Chisinau",
        "GTB Standard Time" => "Europe/Bucharest",
        "Turkey Standard Time" => "Europe/Istanbul",
        "Russian Standard Time" => "Europe/Moscow",
        "Israel Standard Time" => "Asia/Jerusalem",
        "India Standard Time" => "Asia/Kolkata",
        "China Standard Time" => "Asia/Shanghai",
        "Singapore Standard Time" => "Asia/Singapore",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "New Zealand Standard Time" => "Pacific/Auckland",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "E. South America Standard Time" => "America/Sao_Paulo",
        "UTC" | "Coordinated Universal Time" => "UTC",
        _ => return None,
    };
    iana.parse().ok()
}

/// Liest eine Dauer wie `PT1H30M`, `P1D` oder `P2W`.
fn parse_duration(value: &str) -> Option<Duration> {
    let value = value.trim();
    let (negative, rest) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix('P')?;
    let mut total = Duration::zero();
    let mut digits = String::new();
    for c in rest.chars() {
        match c {
            '0'..='9' => digits.push(c),
            'T' => {}
            unit => {
                let n: i64 = digits.parse().ok()?;
                digits.clear();
                total += match unit {
                    'W' => Duration::weeks(n),
                    'D' => Duration::days(n),
                    'H' => Duration::hours(n),
                    'M' => Duration::minutes(n),
                    'S' => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    Some(if negative { -total } else { total })
}

fn resolve(local: NaiveDateTime, zone: Zone, default_tz: Tz) -> DateTime<Utc> {
    let tz = match zone {
        Zone::Utc => return local.and_utc(),
        Zone::Named(tz) => tz,
        Zone::Floating => default_tz,
    };
    match tz.from_local_datetime(&local) {
        LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => dt.with_timezone(&Utc),
        // Die Uhrzeit fällt in die Lücke der Zeitumstellung: eine Stunde später gilt.
        LocalResult::None => tz
            .from_local_datetime(&(local + Duration::hours(1)))
            .earliest()
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|| local.and_utc()),
    }
}

// ---------------------------------------------------------- Wiederholungen

fn parse_weekday(code: &str) -> Option<Weekday> {
    Some(match code.to_ascii_uppercase().as_str() {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

fn parse_rule(raw: &str, start: &EvTime, tz: Tz) -> Option<Rule> {
    let mut rule = Rule {
        freq: Freq::Daily,
        interval: 1,
        count: None,
        until: None,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: Weekday::Mon,
    };
    let mut has_freq = false;
    for part in raw.split(';').filter(|p| !p.trim().is_empty()) {
        let (key, value) = part.split_once('=')?;
        let value = value.trim();
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                rule.freq = match value.to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    // Stündliche und feinere Serien kommen in Kalendern praktisch nicht vor.
                    _ => return None,
                };
                has_freq = true;
            }
            "INTERVAL" => rule.interval = value.parse::<i64>().ok().filter(|n| *n > 0).unwrap_or(1),
            "COUNT" => rule.count = value.parse::<usize>().ok(),
            "UNTIL" => {
                rule.until = parse_time(value, None).map(|until| {
                    if until.all_day {
                        let end_of_day = until.local + Duration::days(1) - Duration::seconds(1);
                        resolve(end_of_day, start.zone, tz)
                    } else if until.zone == Zone::Utc {
                        until.local.and_utc()
                    } else {
                        resolve(until.local, start.zone, tz)
                    }
                });
            }
            "BYDAY" => {
                for item in value.split(',') {
                    let item = item.trim();
                    if item.len() < 2 || !item.is_char_boundary(item.len() - 2) {
                        continue;
                    }
                    let (ordinal, code) = item.split_at(item.len() - 2);
                    if let Some(weekday) = parse_weekday(code) {
                        rule.by_day.push((ordinal.parse::<i32>().unwrap_or(0), weekday));
                    }
                }
            }
            "BYMONTHDAY" => rule.by_month_day = value.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
            "BYMONTH" => rule.by_month = value.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
            "BYSETPOS" => rule.by_set_pos = value.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
            "WKST" => rule.week_start = parse_weekday(value).unwrap_or(Weekday::Mon),
            _ => {}
        }
    }
    has_freq.then_some(rule)
}

fn days_between(week_start: Weekday, day: Weekday) -> i64 {
    ((day.num_days_from_monday() + 7 - week_start.num_days_from_monday()) % 7) as i64
}

fn add_months(year: i32, month: u32, step: i64) -> (i32, u32) {
    let total = year as i64 * 12 + (month as i64 - 1) + step;
    (total.div_euclid(12) as i32, total.rem_euclid(12) as u32 + 1)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = add_months(year, month, 1);
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

/// Kandidaten einer Regel innerhalb eines Monats.
fn month_candidates(rule: &Rule, year: i32, month: u32, default_day: u32) -> Vec<NaiveDate> {
    let len = days_in_month(year, month) as i32;
    let from_month_day = |md: i32| -> Option<NaiveDate> {
        let day = if md > 0 { md } else { len + 1 + md };
        if (1..=len).contains(&day) {
            NaiveDate::from_ymd_opt(year, month, day as u32)
        } else {
            None
        }
    };

    if !rule.by_day.is_empty() {
        let mut dates = Vec::new();
        for &(ordinal, weekday) in &rule.by_day {
            let matching: Vec<NaiveDate> = (1..=len)
                .filter_map(|d| NaiveDate::from_ymd_opt(year, month, d as u32))
                .filter(|d| d.weekday() == weekday)
                .collect();
            if ordinal == 0 {
                dates.extend(matching);
            } else if ordinal > 0 {
                dates.extend(matching.get(ordinal as usize - 1).copied());
            } else {
                let index = matching.len() as i32 + ordinal;
                if index >= 0 {
                    dates.extend(matching.get(index as usize).copied());
                }
            }
        }
        if !rule.by_month_day.is_empty() {
            let allowed: Vec<NaiveDate> = rule.by_month_day.iter().filter_map(|&md| from_month_day(md)).collect();
            dates.retain(|d| allowed.contains(d));
        }
        dates
    } else if !rule.by_month_day.is_empty() {
        rule.by_month_day.iter().filter_map(|&md| from_month_day(md)).collect()
    } else {
        NaiveDate::from_ymd_opt(year, month, default_day).into_iter().collect()
    }
}

/// Lokale Startzeiten einer Serie von DTSTART bis zum Ende des Fensters.
/// Es wird immer ab DTSTART gezählt, damit COUNT korrekt greift.
fn occurrences(event: &RawEvent, rule: &Rule, tz: Tz, window_end: DateTime<Utc>) -> Vec<NaiveDateTime> {
    let first = event.start.local;
    let first_date = first.date();
    let time = first.time();
    let last_date = window_end.date_naive() + Duration::days(2);
    let month_allowed = |d: &NaiveDate| rule.by_month.is_empty() || rule.by_month.contains(&d.month());

    let mut out = Vec::new();
    let mut emitted = 0usize;

    'periods: for n in 0..MAX_PERIODS {
        let step = n * rule.interval;
        let mut dates: Vec<NaiveDate> = match rule.freq {
            Freq::Daily => {
                let Some(date) = first_date.checked_add_signed(Duration::days(step)) else {
                    break;
                };
                if date > last_date {
                    break;
                }
                let weekday_ok = rule.by_day.is_empty() || rule.by_day.iter().any(|(_, wd)| *wd == date.weekday());
                let month_day_ok = rule.by_month_day.is_empty() || rule.by_month_day.contains(&(date.day() as i32));
                if weekday_ok && month_day_ok && month_allowed(&date) {
                    vec![date]
                } else {
                    Vec::new()
                }
            }
            Freq::Weekly => {
                let first_week = first_date - Duration::days(days_between(rule.week_start, first_date.weekday()));
                let Some(week) = first_week.checked_add_signed(Duration::weeks(step)) else {
                    break;
                };
                if week > last_date {
                    break;
                }
                let weekdays: Vec<Weekday> = if rule.by_day.is_empty() {
                    vec![first_date.weekday()]
                } else {
                    rule.by_day.iter().map(|(_, wd)| *wd).collect()
                };
                weekdays
                    .into_iter()
                    .map(|wd| week + Duration::days(days_between(rule.week_start, wd)))
                    .filter(|d| month_allowed(d))
                    .collect()
            }
            Freq::Monthly => {
                let (year, month) = add_months(first_date.year(), first_date.month(), step);
                match NaiveDate::from_ymd_opt(year, month, 1) {
                    Some(month_start) if month_start <= last_date => {}
                    _ => break,
                }
                if rule.by_month.is_empty() || rule.by_month.contains(&month) {
                    month_candidates(rule, year, month, first_date.day())
                } else {
                    Vec::new()
                }
            }
            Freq::Yearly => {
                let year = first_date.year() + step as i32;
                match NaiveDate::from_ymd_opt(year, 1, 1) {
                    Some(year_start) if year_start <= last_date => {}
                    _ => break,
                }
                let months = if rule.by_month.is_empty() {
                    vec![first_date.month()]
                } else {
                    rule.by_month.clone()
                };
                months
                    .into_iter()
                    .flat_map(|month| month_candidates(rule, year, month, first_date.day()))
                    .collect()
            }
        };
        dates.sort();
        dates.dedup();

        if !rule.by_set_pos.is_empty() {
            let len = dates.len() as i32;
            let mut picked: Vec<NaiveDate> = rule
                .by_set_pos
                .iter()
                .filter_map(|&pos| {
                    let index = if pos > 0 { pos - 1 } else { len + pos };
                    if (0..len).contains(&index) {
                        dates.get(index as usize).copied()
                    } else {
                        None
                    }
                })
                .collect();
            picked.sort();
            picked.dedup();
            dates = picked;
        }

        for date in dates {
            let local = date.and_time(time);
            if local < first {
                continue;
            }
            let utc = resolve(local, event.start.zone, tz);
            if rule.until.is_some_and(|until| utc > until) || utc > window_end {
                break 'periods;
            }
            out.push(local);
            emitted += 1;
            if rule.count.is_some_and(|count| emitted >= count) {
                break 'periods;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_window_starts_on_the_monday_before_the_first() {
        let tz: Tz = "Europe/Vienna".parse().unwrap();
        // Der 1. Dezember 2026 ist ein Dienstag: das Raster beginnt am Montag, 30. November.
        let now = Utc.with_ymd_and_hms(2026, 12, 17, 9, 0, 0).unwrap();
        let (from, to) = month_window(now, tz);
        assert_eq!(from.to_rfc3339(), "2026-11-29T23:00:00+00:00");
        assert_eq!(to - from, Duration::days(42));
        // Maßgeblich ist der Monat in der globalen Zeitzone: 23:30 UTC am 30. Juni
        // ist in Wien schon der 1. Juli, ein Mittwoch.
        let june = Utc.with_ymd_and_hms(2026, 6, 30, 23, 30, 0).unwrap();
        assert_eq!(month_window(june, tz).0.to_rfc3339(), "2026-06-28T22:00:00+00:00");
    }

    const BERLIN: Tz = chrono_tz::Europe::Berlin;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn calendar(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Team\r\n{events}END:VCALENDAR\r\n")
    }

    fn starts(occurrences: &[Occurrence]) -> Vec<String> {
        let mut list: Vec<String> = occurrences
            .iter()
            .map(|o| o.start.to_rfc3339_opts(SecondsFormat::Secs, true))
            .collect();
        list.sort();
        list
    }

    #[test]
    fn weekly_series_respects_exdate_and_daylight_saving() {
        let ics = calendar(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Standup\\, kurz\r\n\
             DTSTART;TZID=Europe/Berlin:20260302T090000\r\nDTEND;TZID=Europe/Berlin:20260302T093000\r\n\
             RRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\nEXDATE;TZID=Europe/Berlin:20260325T090000\r\nEND:VEVENT\r\n",
        );
        let (name, list) =
            parse_calendar(&ics, BERLIN, utc("2026-03-23T00:00:00Z"), utc("2026-04-01T00:00:00Z")).unwrap();
        assert_eq!(name.as_deref(), Some("Team"));
        // 23.03. ist noch Winterzeit (UTC+1), 30.03. bereits Sommerzeit (UTC+2).
        assert_eq!(starts(&list), vec!["2026-03-23T08:00:00Z", "2026-03-30T07:00:00Z"]);
        assert_eq!(list[0].title, "Standup, kurz");
        assert_eq!(list[0].end - list[0].start, Duration::minutes(30));
    }

    #[test]
    fn all_day_series_honours_count_and_drops_past_days() {
        let ics = calendar(
            "BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Urlaub\r\nDTSTART;VALUE=DATE:20260101\r\n\
             RRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n",
        );
        let (_, list) = parse_calendar(&ics, BERLIN, utc("2026-01-02T12:00:00Z"), utc("2026-02-01T00:00:00Z")).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|o| o.all_day));
        let mut days: Vec<String> = list.iter().map(|o| o.start_date.to_string()).collect();
        days.sort();
        assert_eq!(days, vec!["2026-01-02", "2026-01-03"]);
        assert_eq!(list[0].start_date, list[0].end_date);
    }

    #[test]
    fn monthly_last_friday() {
        let ics = calendar(
            "BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Review\r\nDTSTART:20260130T180000Z\r\n\
             RRULE:FREQ=MONTHLY;BYDAY=-1FR\r\nEND:VEVENT\r\n",
        );
        let (_, list) = parse_calendar(&ics, BERLIN, utc("2026-02-01T00:00:00Z"), utc("2026-04-30T00:00:00Z")).unwrap();
        assert_eq!(
            starts(&list),
            vec!["2026-02-27T18:00:00Z", "2026-03-27T18:00:00Z", "2026-04-24T18:00:00Z"]
        );
    }

    #[test]
    fn moved_occurrence_replaces_the_regular_one() {
        let ics = calendar(
            "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Sport\r\nDTSTART:20260105T170000Z\r\nDURATION:PT1H\r\n\
             RRULE:FREQ=WEEKLY;UNTIL=20260119T170000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Sport (verlegt)\r\nRECURRENCE-ID:20260112T170000Z\r\n\
             DTSTART:20260113T180000Z\r\nDURATION:PT1H\r\nEND:VEVENT\r\n",
        );
        let (_, list) = parse_calendar(&ics, BERLIN, utc("2026-01-01T00:00:00Z"), utc("2026-03-01T00:00:00Z")).unwrap();
        assert_eq!(
            starts(&list),
            vec!["2026-01-05T17:00:00Z", "2026-01-13T18:00:00Z", "2026-01-19T17:00:00Z"]
        );
    }

    #[test]
    fn single_event_in_the_past_is_dropped() {
        let ics = calendar("BEGIN:VEVENT\r\nUID:e\r\nSUMMARY:Alt\r\nDTSTART:20250101T100000Z\r\nEND:VEVENT\r\n");
        let (_, list) = parse_calendar(&ics, BERLIN, utc("2026-01-01T00:00:00Z"), utc("2026-02-01T00:00:00Z")).unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn rejects_non_calendar_text() {
        assert!(parse_calendar("<html></html>", BERLIN, utc("2026-01-01T00:00:00Z"), utc("2026-02-01T00:00:00Z")).is_err());
    }
}
