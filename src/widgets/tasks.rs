//! Aufgaben- und Einkaufslisten aus verbundenen Konten (CalDAV, Microsoft To Do).

use anyhow::{anyhow, bail, Result};
use chrono::NaiveDate;
use chrono_tz::Tz;
use serde_json::{json, Value};

use super::calendar::{date_of, param, unescape};
use super::FetchCtx;

const PALETTE: &[&str] = &[
    "#7dd3fc", "#fca5a5", "#86efac", "#fcd34d", "#c4b5fd", "#f9a8d4", "#fdba74", "#5eead4",
];

/// Eine offene Aufgabe. Erledigte Aufgaben werden gar nicht erst eingelesen.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub title: String,
    /// Fälligkeitstag in der globalen Zeitzone.
    pub due: Option<NaiveDate>,
    pub important: bool,
}

/// Liest die offenen Aufgaben aus iCal-Text (VTODO).
pub fn parse_todos(text: &str, tz: Tz) -> Result<Vec<Task>> {
    let mut tasks = Vec::new();
    for calendar in ical::IcalParser::new(text.as_bytes()) {
        let calendar = calendar.map_err(|e| anyhow!("Ungültige iCal-Daten: {e:?}"))?;
        for todo in &calendar.todos {
            let mut title = String::new();
            let mut due = None;
            let mut important = false;
            let mut done = false;
            for prop in &todo.properties {
                let value = prop.value.as_deref().unwrap_or("");
                match prop.name.to_ascii_uppercase().as_str() {
                    "SUMMARY" => title = unescape(value).trim().to_string(),
                    "STATUS" => done |= matches!(value.trim().to_ascii_uppercase().as_str(), "COMPLETED" | "CANCELLED"),
                    "COMPLETED" => done = true,
                    "DUE" => due = date_of(value, param(prop, "TZID"), tz),
                    // iCal: 1 ist die höchste Priorität, 5 die mittlere, 0 bedeutet „keine“.
                    "PRIORITY" => important = matches!(value.trim().parse::<u8>(), Ok(1..=4)),
                    _ => {}
                }
            }
            if !done && !title.is_empty() {
                tasks.push(Task { title, due, important });
            }
        }
    }
    Ok(tasks)
}

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let lists = cfg["lists"].as_array().map(Vec::as_slice).unwrap_or_default();
    if lists.is_empty() {
        bail!("Keine Liste ausgewählt");
    }
    let max_items = cfg["max_items"].as_i64().unwrap_or(10).clamp(1, 50) as usize;

    let mut tasks: Vec<(Task, usize, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for (index, source) in lists.iter().enumerate() {
        let text = |key: &str| source[key].as_str().unwrap_or("");
        match crate::accounts::load_tasks(&ctx.pool, &ctx.http, text("account"), text("list"), ctx.tz).await {
            Ok(found) => tasks.extend(found.into_iter().map(|task| (task, index, text("name").to_string()))),
            Err(e) => errors.push(format!("Liste {}: {e:#}", index + 1)),
        }
    }
    if errors.len() == lists.len() {
        bail!(errors.join("; "));
    }

    // Fällige Aufgaben zuerst, nach Datum; danach die ohne Datum, Wichtiges voran.
    tasks.sort_by(|(a, ..), (b, ..)| {
        (a.due.is_none(), a.due, !a.important, a.title.to_lowercase()).cmp(&(
            b.due.is_none(),
            b.due,
            !b.important,
            b.title.to_lowercase(),
        ))
    });
    let total = tasks.len();
    tasks.truncate(max_items);

    let items: Vec<Value> = tasks
        .into_iter()
        .map(|(task, index, list)| {
            json!({
                "title": task.title,
                "due": task.due.map(|d| d.to_string()),
                "important": task.important,
                "list": list,
                "color": PALETTE[index % PALETTE.len()],
            })
        })
        .collect();
    Ok(json!({ "tasks": items, "total": total, "errors": errors }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODOS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTODO\r\nUID:1\r\nSUMMARY:Milch\\, Brot\r\nSTATUS:NEEDS-ACTION\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:2\r\nSUMMARY:Steuer abgeben\r\nDUE;VALUE=DATE:20261215\r\nPRIORITY:1\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:3\r\nSUMMARY:Erledigt\r\nSTATUS:COMPLETED\r\nCOMPLETED:20261201T100000Z\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:4\r\nSUMMARY:Anruf\r\nDUE:20261205T230000Z\r\nPRIORITY:9\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:5\r\nSTATUS:NEEDS-ACTION\r\nEND:VTODO\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn open_todos_are_read() {
        let tasks = parse_todos(TODOS, chrono_tz::Europe::Vienna).unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0], Task { title: "Milch, Brot".into(), due: None, important: false });
        assert_eq!(tasks[1].due, NaiveDate::from_ymd_opt(2026, 12, 15));
        assert!(tasks[1].important);
        // 23 Uhr UTC ist in Wien bereits der Folgetag.
        assert_eq!(tasks[2].due, NaiveDate::from_ymd_opt(2026, 12, 6));
        assert!(!tasks[2].important);
    }

    #[test]
    fn text_without_todos_gives_an_empty_list() {
        assert!(parse_todos("", chrono_tz::UTC).unwrap().is_empty());
        let events_only = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:x\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert!(parse_todos(events_only, chrono_tz::UTC).unwrap().is_empty());
    }
}
