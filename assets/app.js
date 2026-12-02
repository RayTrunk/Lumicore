// Lumicore – gemeinsamer Display-Code: Widget-Darstellung, Bühne und WebSocket-Client.
(() => {
  'use strict';

  const { t, translate, locale: LOCALE } = window.I18N;

  const esc = (s) =>
    String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

  const FONTS = {
    inter: '"Inter", "Roboto", system-ui, -apple-system, "Segoe UI", "Helvetica Neue", Arial, sans-serif',
    roboto: '"Roboto", "Inter", system-ui, -apple-system, "Segoe UI", "Helvetica Neue", Arial, sans-serif',
    serif: '"Source Serif 4", "Iowan Old Style", "Palatino Linotype", Palatino, "Book Antiqua", Georgia, serif',
    mono: '"JetBrains Mono", "SF Mono", "Cascadia Mono", Consolas, "Liberation Mono", monospace',
  };

  // ------------------------------------------------------------------ Icons

  const svg = (inner) =>
    `<svg viewBox="0 0 64 64" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;

  const rays = (cx, cy, r1, r2, n = 8) =>
    Array.from({ length: n }, (_, i) => {
      const a = (i * 2 * Math.PI) / n;
      const p = (r) => `${(cx + Math.cos(a) * r).toFixed(1)} ${(cy + Math.sin(a) * r).toFixed(1)}`;
      return `<path d="M${p(r1)}L${p(r2)}"/>`;
    }).join('');

  const CLOUD = '<path class="cloud" d="M18 40h28a9 9 0 0 0 .9-17.95A13 13 0 0 0 21.6 20.6 10 10 0 0 0 18 40z"/>';
  const MOON = 'M56 34.1A24 24 0 1 1 29.9 8a18.7 18.7 0 0 0 26.1 26.1z';
  const cloudHigh = `<g transform="translate(0 -7)">${CLOUD}</g>`;
  const dot = (x, y) => `<circle cx="${x}" cy="${y}" r="1.7" fill="currentColor" stroke="none"/>`;

  const ICONS = {
    'clear-day': svg(`<circle cx="32" cy="32" r="10"/>${rays(32, 32, 16, 22)}`),
    'clear-night': svg(`<path d="${MOON}" transform="translate(6 6) scale(.8)"/>`),
    'partly-day': svg(
      `<g class="duo"><circle cx="24" cy="20" r="7"/>${rays(24, 20, 11, 15)}</g><g transform="translate(4 6)">${CLOUD}</g>`,
    ),
    'partly-night': svg(
      `<path class="duo" d="${MOON}" transform="translate(6 2) scale(.42)"/><g transform="translate(4 6)">${CLOUD}</g>`,
    ),
    cloudy: svg(
      `<g class="duo" transform="translate(12 -2) scale(.75)">${CLOUD}</g><g transform="translate(-2 8)">${CLOUD}</g>`,
    ),
    fog: svg(`${cloudHigh}<path class="duo" d="M14 44h36M20 52h24"/>`),
    drizzle: svg(`${cloudHigh}<path d="M24 42v3M32 47v3M40 42v3"/>`),
    rain: svg(`${cloudHigh}<path d="M24 41l-3 9M33 41l-3 9M42 41l-3 9"/>`),
    sleet: svg(`${cloudHigh}<path d="M24 41l-3 9M42 41l-3 9"/>${dot(32, 47)}`),
    snow: svg(`${cloudHigh}${dot(22, 43)}${dot(32, 43)}${dot(42, 43)}${dot(27, 51)}${dot(37, 51)}`),
    thunder: svg(`${cloudHigh}<path d="M34 37l-7 10h8l-4 10"/>`),
  };

  // --------------------------------------------------------------- Helfer

  function safeTimeZone(tz) {
    if (!tz) return undefined;
    try {
      new Intl.DateTimeFormat(LOCALE, { timeZone: tz });
      return tz;
    } catch {
      return undefined;
    }
  }

  const partsOf = (fmt, date) => Object.fromEntries(fmt.formatToParts(date).map((p) => [p.type, p.value]));

  /** Tage zwischen zwei Datumsangaben im Format JJJJ-MM-TT. */
  const dayDiff = (from, to) => Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 864e5);

  const round = (n) => (typeof n === 'number' ? Math.round(n) : null);

  // ------------------------------------------------------------ Nachtmodus

  const minutesOfDay = (text) => {
    const match = /^(\d{2}):(\d{2})$/.exec(text || '');
    return match ? Number(match[1]) * 60 + Number(match[2]) : null;
  };

  /** Liegt `now` im Nachtfenster des Themes? Das Fenster darf über Mitternacht reichen. */
  function isNight(theme, timeZone, now) {
    const start = minutesOfDay(theme.night_start);
    const end = minutesOfDay(theme.night_end);
    if (start === null || end === null || start === end) return false;
    const fmt = new Intl.DateTimeFormat('en-US', {
      timeZone: safeTimeZone(timeZone),
      hour: 'numeric',
      minute: 'numeric',
      hourCycle: 'h23',
    });
    const p = partsOf(fmt, new Date(now));
    const current = Number(p.hour) * 60 + Number(p.minute);
    return start < end ? current >= start && current < end : current >= start || current < end;
  }

  /** Versatz in Pixeln, den der Einbrennschutz der Reihe nach durchläuft. */
  const PIXEL_SHIFT = [[0, 0], [3, 0], [3, 3], [0, 3], [-3, 3], [-3, 0], [-3, -3], [0, -3], [3, -3]];

  // ------------------------------------------------------------------- Uhr

  function clockView(body, widget, ctx) {
    const cfg = widget.config || {};
    const timeZone = safeTimeZone(cfg.timezone || ctx.settings?.timezone);
    const hour12 = cfg.hour_format === '12';
    const timeFmt = new Intl.DateTimeFormat('en-US', {
      timeZone,
      hour: 'numeric',
      minute: '2-digit',
      second: '2-digit',
      hourCycle: hour12 ? 'h12' : 'h23',
    });
    const handFmt = new Intl.DateTimeFormat('en-US', {
      timeZone,
      hour: 'numeric',
      minute: 'numeric',
      second: 'numeric',
      hourCycle: 'h23',
    });
    const dateOptions = {
      long: [LOCALE, { weekday: 'long', day: 'numeric', month: 'long' }],
      medium: [LOCALE, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' }],
      short: [LOCALE, { day: '2-digit', month: '2-digit', year: 'numeric' }],
      iso: ['sv-SE', { year: 'numeric', month: '2-digit', day: '2-digit' }],
    }[cfg.date_format];
    const dateFmt = dateOptions ? new Intl.DateTimeFormat(dateOptions[0], { timeZone, ...dateOptions[1] }) : null;
    const preset = ['analog', 'typographic'].includes(cfg.preset) ? cfg.preset : 'digital';
    const seconds = cfg.show_seconds !== false;

    const root = document.createElement('div');
    root.className = `clock clock-${preset}`;
    if (preset === 'analog') {
      const ticks = Array.from({ length: 60 }, (_, i) => {
        const major = i % 5 === 0;
        return `<line class="${major ? 'tick major' : 'tick'}" x1="100" y1="${major ? 12 : 14}" x2="100" y2="${major ? 24 : 18}" transform="rotate(${i * 6} 100 100)"/>`;
      }).join('');
      root.innerHTML = `
        <svg class="dial" viewBox="0 0 200 200" aria-hidden="true">
          ${ticks}
          <line class="hand hour" x1="100" y1="108" x2="100" y2="52"/>
          <line class="hand minute" x1="100" y1="112" x2="100" y2="28"/>
          ${seconds ? '<line class="hand second" x1="100" y1="118" x2="100" y2="22"/>' : ''}
          <circle class="hub" cx="100" cy="100" r="4"/>
        </svg>
        <div class="date"></div>`;
    } else if (preset === 'typographic') {
      root.innerHTML = `<div class="time"><span class="hh"></span><span class="mm"></span></div><div class="date"></div>`;
    } else {
      root.innerHTML = `<div class="time"><span class="hm"></span><span class="sec"></span><span class="ampm"></span></div><div class="date"></div>`;
    }
    body.append(root);
    const q = (sel) => root.querySelector(sel);
    const dateEl = q('.date');
    if (!dateFmt) dateEl.remove();

    let last = '';
    const tick = (now) => {
      const date = new Date(now);
      const p = partsOf(timeFmt, date);
      const key = `${p.hour}:${p.minute}:${seconds || preset === 'analog' ? p.second : ''}`;
      if (key === last) return;
      last = key;
      const hour = hour12 ? p.hour : p.hour.padStart(2, '0');
      if (preset === 'analog') {
        const h = partsOf(handFmt, date);
        const s = Number(h.second);
        const m = Number(h.minute) + s / 60;
        const hr = (Number(h.hour) % 12) + m / 60;
        q('.hour').setAttribute('transform', `rotate(${hr * 30} 100 100)`);
        q('.minute').setAttribute('transform', `rotate(${m * 6} 100 100)`);
        q('.second')?.setAttribute('transform', `rotate(${s * 6} 100 100)`);
      } else if (preset === 'typographic') {
        q('.hh').textContent = hour;
        q('.mm').textContent = p.minute;
      } else {
        q('.hm').textContent = `${hour}:${p.minute}`;
        q('.sec').textContent = seconds ? p.second : '';
        q('.ampm').textContent = hour12 ? p.dayPeriod || '' : '';
      }
      if (dateFmt) dateEl.textContent = dateFmt.format(date);
    };
    tick(Date.now());
    return { tick };
  }

  // ---------------------------------------------------------------- Wetter

  function weatherView(body, widget) {
    const cfg = widget.config || {};
    const root = document.createElement('div');
    root.className = 'wx';
    body.append(root);
    const weekday = new Intl.DateTimeFormat(LOCALE, { weekday: 'short', timeZone: 'UTC' });

    const update = (p) => {
      const c = p.current || {};
      const meta = [];
      if (cfg.show_feels_like !== false && round(c.apparent) !== null) meta.push(t('Gefühlt {0}°', round(c.apparent)));
      if (cfg.show_details !== false) {
        if (round(c.humidity) !== null) meta.push(`${round(c.humidity)} %`);
        if (round(c.wind) !== null) meta.push(`${round(c.wind)} ${esc(p.wind_unit)}`);
      }
      const days = (p.daily || [])
        .map((d, i) => {
          const label = i === 0 ? t('Heute') : weekday.format(new Date(`${d.date}T12:00:00Z`)).replace('.', '');
          return `<div class="wx-day">
              <span class="d">${esc(label)}</span>
              ${ICONS[d.icon] || ICONS.cloudy}
              <span class="hi">${round(d.max) ?? '–'}°</span>
              <span class="lo">${round(d.min) ?? '–'}°</span>
            </div>`;
        })
        .join('');
      root.innerHTML = `
        <div class="wx-now">
          <div class="wx-icon">${ICONS[c.icon] || ICONS.cloudy}</div>
          <div class="wx-temp">${round(c.temperature) ?? '–'}<span class="deg">${esc(p.unit || '°')}</span></div>
          <div class="wx-meta">
            <div class="wx-loc">${esc(p.location)}</div>
            <div class="wx-desc">${esc(translate(c.description))}</div>
            ${meta.length ? `<div class="wx-feels">${meta.join(' · ')}</div>` : ''}
          </div>
        </div>
        ${days ? `<div class="wx-days">${days}</div>` : ''}`;
    };
    return { update };
  }

  // -------------------------------------------------------------- Kalender

  function calendarView(body, widget, ctx) {
    const cfg = widget.config || {};
    const timeZone = safeTimeZone(ctx.settings?.timezone);
    const dayKeyFmt = new Intl.DateTimeFormat('sv-SE', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit' });
    const timeFmt = new Intl.DateTimeFormat(LOCALE, { timeZone, hour: '2-digit', minute: '2-digit' });
    const weekdayFmt = new Intl.DateTimeFormat(LOCALE, { timeZone, weekday: 'long' });
    const dateFmt = new Intl.DateTimeFormat(LOCALE, { timeZone, weekday: 'short', day: 'numeric', month: 'short' });
    const plainDateFmt = new Intl.DateTimeFormat(LOCALE, { timeZone: 'UTC', weekday: 'short', day: 'numeric', month: 'short' });
    const plainDate = (s) => plainDateFmt.format(new Date(`${s}T12:00:00Z`));

    const month = cfg.view === 'month';
    const root = document.createElement('div');
    root.className = month ? 'cal-month' : 'cal';
    body.append(root);
    let events = [];
    let lastMinute = -1;

    const monthFmt = new Intl.DateTimeFormat(LOCALE, { timeZone: 'UTC', month: 'long', year: 'numeric' });
    const noon = (key) => new Date(`${key}T12:00:00Z`);
    const addDays = (key, n) => {
      const date = noon(key);
      date.setUTCDate(date.getUTCDate() + n);
      return date.toISOString().slice(0, 10);
    };

    /** Monatsraster: Wochen von Montag bis Sonntag, jeder Tag mit seinen Terminen. */
    const renderMonth = () => {
      const today = dayKeyFmt.format(new Date());
      const first = `${today.slice(0, 8)}01`;
      const offset = (noon(first).getUTCDay() + 6) % 7;
      const start = addDays(first, -offset);
      const daysInMonth = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)), 0)).getUTCDate();
      const weeks = Math.ceil((offset + daysInMonth) / 7);

      // Mehrtägige Termine stehen an jedem ihrer Tage.
      const byDay = new Map();
      for (const ev of events) {
        const startAt = new Date(ev.start);
        const endAt = new Date(ev.end);
        const from = ev.all_day ? ev.start_date : dayKeyFmt.format(startAt);
        const to = ev.all_day ? ev.end_date : dayKeyFmt.format(endAt > startAt ? new Date(endAt - 1) : startAt);
        for (let day = from, n = 0; day <= to && n < 62; day = addDays(day, 1), n++) {
          if (!byDay.has(day)) byDay.set(day, []);
          byDay.get(day).push({ ev, first: day === from });
        }
      }

      let cells = '';
      for (let i = 0; i < weeks * 7; i++) {
        const key = addDays(start, i);
        const list = byDay.get(key) || [];
        // Bei mehr als drei Terminen weichen die letzten einem „+n“.
        const shown = list.length > 3 ? list.slice(0, 2) : list;
        const classes = ['cm-day', key === today ? 'is-today' : '', key.slice(0, 7) !== today.slice(0, 7) ? 'is-other' : ''];
        cells += `<div class="${classes.filter(Boolean).join(' ')}">
            <span class="cm-num">${Number(key.slice(8))}</span>
            ${shown
              .map(({ ev, first: isFirst }) => {
                const time = !ev.all_day && isFirst ? `<span class="cm-time">${esc(timeFmt.format(new Date(ev.start)))}</span> ` : '';
                return `<div class="cm-ev" style="--c:${esc(ev.color)}">${time}${esc(ev.title)}</div>`;
              })
              .join('')}
            ${list.length > shown.length ? `<div class="cm-more">+${list.length - shown.length}</div>` : ''}
          </div>`;
      }
      root.style.setProperty('--weeks', weeks);
      root.innerHTML = `
        <div class="cm-head">${esc(monthFmt.format(noon(first)))}</div>
        <div class="cm-grid">
          ${weekdays.map((day) => `<div class="cm-wd">${day}</div>`).join('')}
          ${cells}
        </div>`;
    };

    // Montag bis Sonntag in der Sprache der Oberfläche; der 1. Januar 2024 war ein Montag.
    const weekdayShort = new Intl.DateTimeFormat(LOCALE, { weekday: 'short', timeZone: 'UTC' });
    const weekdays = Array.from({ length: 7 }, (_, i) => weekdayShort.format(new Date(Date.UTC(2024, 0, 1 + i))).slice(0, 2));

    const when = (ev, now, today) => {
      if (ev.all_day) {
        const untilStart = dayDiff(today, ev.start_date);
        const untilEnd = dayDiff(today, ev.end_date);
        if (untilStart <= 0) return untilEnd > 0 ? t('Heute · bis {0}', plainDate(ev.end_date)) : t('Heute · ganztägig');
        if (untilStart === 1) return t('Morgen · ganztägig');
        return t('{0} · ganztägig', plainDate(ev.start_date));
      }
      const start = new Date(ev.start);
      const end = new Date(ev.end);
      const time = timeFmt.format(start);
      if (start <= now) return end > now ? t('Jetzt · bis {0}', timeFmt.format(end)) : t('Jetzt');
      const minutes = Math.round((start - now) / 60000);
      if (minutes < 60) return t('In {0} Min. · {1}', Math.max(minutes, 1), time);
      const days = dayDiff(today, dayKeyFmt.format(start));
      if (days === 0) return minutes < 360 ? t('In {0} Std. · {1}', Math.round(minutes / 60), time) : t('Heute · {0}', time);
      if (days === 1) return t('Morgen · {0}', time);
      if (days < 7) return `${weekdayFmt.format(start)} · ${time}`;
      return `${dateFmt.format(start)} · ${time}`;
    };

    const render = () => {
      if (month) return renderMonth();
      const now = new Date();
      const today = dayKeyFmt.format(now);
      const visible = events.filter((ev) => {
        if (ev.all_day) return dayDiff(today, ev.end_date) >= 0;
        const start = new Date(ev.start);
        const end = new Date(ev.end);
        return end > start ? end > now : now - start < 60000;
      });
      if (!visible.length) {
        root.innerHTML = `<div class="cal-empty">${t('Keine anstehenden Termine')}</div>`;
        return;
      }
      root.innerHTML = visible
        .map((ev) => {
          const place = cfg.show_location !== false && ev.location ? `<div class="cal-loc">${esc(ev.location)}</div>` : '';
          return `<div class="cal-item" style="--c:${esc(ev.color)}">
              <span class="cal-dot"></span>
              <div class="cal-text">
                <div class="cal-title">${esc(ev.title)}</div>
                <div class="cal-when">${esc(when(ev, now, today))}</div>
                ${place}
              </div>
            </div>`;
        })
        .join('');
    };

    return {
      update(p) {
        events = Array.isArray(p.events) ? p.events : [];
        render();
      },
      tick(now) {
        const minute = Math.floor(now / 60000);
        if (minute !== lastMinute) {
          lastMinute = minute;
          render();
        }
      },
    };
  }

  // -------------------------------------------------------------- Aufgaben

  function tasksView(body, widget, ctx) {
    const cfg = widget.config || {};
    const timeZone = safeTimeZone(ctx.settings?.timezone);
    const dayKeyFmt = new Intl.DateTimeFormat('sv-SE', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit' });
    const plainDateFmt = new Intl.DateTimeFormat(LOCALE, { timeZone: 'UTC', weekday: 'short', day: 'numeric', month: 'short' });
    const plainDate = (s) => plainDateFmt.format(new Date(`${s}T12:00:00Z`));

    const root = document.createElement('div');
    root.className = 'tasks';
    body.append(root);
    let tasks = [];
    let total = 0;
    let lastDay = '';

    const dueLabel = (days, due) => {
      if (days < -1) return t('Seit {0} fällig', plainDate(due));
      if (days === -1) return t('Seit gestern fällig');
      if (days === 0) return t('Heute');
      if (days === 1) return t('Morgen');
      return plainDate(due);
    };

    const render = () => {
      const today = dayKeyFmt.format(new Date());
      lastDay = today;
      if (!tasks.length) {
        root.innerHTML = `<div class="cal-empty">${t('Alles erledigt')}</div>`;
        return;
      }
      const items = tasks.map((task) => {
        const days = task.due ? dayDiff(today, task.due) : null;
        const meta = [
          cfg.show_due !== false && task.due ? dueLabel(days, task.due) : '',
          cfg.show_list && task.list ? task.list : '',
        ].filter(Boolean);
        const classes = ['task', days !== null && days < 0 ? 'is-overdue' : '', task.important ? 'is-important' : ''];
        return `<div class="${classes.filter(Boolean).join(' ')}" style="--c:${esc(task.color)}">
            <span class="task-box"></span>
            <div class="cal-text">
              <div class="cal-title">${esc(task.title)}</div>
              ${meta.length ? `<div class="cal-when">${esc(meta.join(' · '))}</div>` : ''}
            </div>
          </div>`;
      });
      const more = total - tasks.length;
      if (more > 0) items.push(`<div class="task-more">${t('und {0} weitere', more)}</div>`);
      root.innerHTML = items.join('');
    };

    return {
      update(p) {
        tasks = Array.isArray(p.tasks) ? p.tasks : [];
        total = Number(p.total) || tasks.length;
        render();
      },
      tick() {
        // „Heute“ und „Morgen“ wandern mit dem Tageswechsel weiter.
        if (dayKeyFmt.format(new Date()) !== lastDay) render();
      },
    };
  }

  // -------------------------------------------------------- Home Assistant

  const HA_STATES = {
    on: 'An', off: 'Aus', home: 'Zuhause', not_home: 'Unterwegs', open: 'Offen', closed: 'Geschlossen',
    opening: 'Öffnet', closing: 'Schließt', locked: 'Verriegelt', unlocked: 'Entriegelt', playing: 'Läuft',
    paused: 'Pausiert', idle: 'Bereit', standby: 'Bereit', heat: 'Heizen', cool: 'Kühlen', auto: 'Automatik',
    charging: 'Lädt', cleaning: 'Reinigt', docked: 'Angedockt', armed_home: 'Scharf (zu Hause)',
    armed_away: 'Scharf (abwesend)', disarmed: 'Unscharf', triggered: 'Alarm', unavailable: '–', unknown: '–',
  };
  // Binäre Sensoren melden nur „on“ oder „off“; die Bedeutung hängt von ihrer Art ab.
  const HA_BINARY = {
    door: ['Offen', 'Geschlossen'], window: ['Offen', 'Geschlossen'], opening: ['Offen', 'Geschlossen'],
    garage_door: ['Offen', 'Geschlossen'], lock: ['Entriegelt', 'Verriegelt'], motion: ['Bewegung', 'Ruhig'],
    occupancy: ['Belegt', 'Frei'], presence: ['Anwesend', 'Abwesend'], moisture: ['Nass', 'Trocken'],
    smoke: ['Rauch', 'Kein Rauch'], gas: ['Gas', 'Kein Gas'], problem: ['Problem', 'In Ordnung'],
    battery: ['Schwach', 'In Ordnung'], connectivity: ['Verbunden', 'Getrennt'], plug: ['An', 'Aus'],
    power: ['An', 'Aus'], light: ['Hell', 'Dunkel'], update: ['Update verfügbar', 'Aktuell'],
  };
  const HA_ACTIVE = new Set(['on', 'open', 'home', 'playing', 'unlocked', 'heat', 'cool', 'cleaning', 'triggered']);

  function homeAssistantView(body, widget) {
    const cfg = widget.config || {};
    const decimals = Number.isInteger(cfg.decimals) ? cfg.decimals : 1;
    const numberFmt = new Intl.NumberFormat(LOCALE, { maximumFractionDigits: decimals });
    const root = document.createElement('div');
    root.className = `ha ha-${cfg.layout === 'tiles' ? 'tiles' : 'list'}`;
    body.append(root);

    const valueOf = (e) => {
      if (typeof e.number === 'number') return [numberFmt.format(e.number), e.unit || ''];
      const binary = e.domain === 'binary_sensor' ? HA_BINARY[e.device_class] : null;
      if (binary && (e.state === 'on' || e.state === 'off')) return [t(binary[e.state === 'on' ? 0 : 1]), ''];
      return [HA_STATES[e.state] === undefined ? e.state : t(HA_STATES[e.state]), ''];
    };

    return {
      update(p) {
        const entities = Array.isArray(p.entities) ? p.entities : [];
        root.innerHTML = entities
          .map((e) => {
            const [value, unit] = valueOf(e);
            const active = typeof e.number !== 'number' && HA_ACTIVE.has(e.state);
            return `<div class="ha-item${active ? ' is-active' : ''}">
                <span class="ha-name">${esc(e.name)}</span>
                <span class="ha-value">${esc(value)}${unit ? `<span class="ha-unit">${esc(unit)}</span>` : ''}</span>
              </div>`;
          })
          .join('');
      },
    };
  }

  // ------------------------------------------------------------- REST/JSON

  function restView(body, widget) {
    const cfg = widget.config || {};
    const root = document.createElement('div');
    root.className = 'rest';
    body.append(root);
    const decimals = Number.isInteger(cfg.decimals) ? cfg.decimals : 1;
    const numberFmt = new Intl.NumberFormat(LOCALE, { minimumFractionDigits: decimals, maximumFractionDigits: decimals });

    return {
      update(p) {
        const value = typeof p.number === 'number' ? numberFmt.format(p.number) : p.text;
        root.classList.toggle('is-alert', !!p.alert);
        root.style.setProperty('--alert', cfg.alert_color || '#f87171');
        root.classList.toggle('is-text', typeof p.number !== 'number');
        root.innerHTML = `
          ${cfg.label ? `<div class="rest-label">${esc(cfg.label)}</div>` : ''}
          <div class="rest-value">${esc(value)}${cfg.unit ? `<span class="rest-unit">${esc(cfg.unit)}</span>` : ''}</div>`;
      },
    };
  }

  function unknownView(body, widget) {
    body.innerHTML = `<div class="w-note">${esc(t('Unbekannter Widget-Typ „{0}“', widget.widget_type))}</div>`;
    return {};
  }

  // ----------------------------------------------------------------- Fotos

  function photosView(body, widget) {
    const cfg = widget.config || {};
    const photos = Array.isArray(cfg.photos) ? cfg.photos : [];
    const root = document.createElement('div');
    root.className = `photos fit-${cfg.fit === 'contain' ? 'contain' : 'cover'}`;
    body.append(root);
    if (!photos.length) {
      root.innerHTML = `<div class="photos-empty">${t('Noch keine Fotos')}</div>`;
      return {};
    }

    // Zwei übereinanderliegende Bilder: das neue wird im Hintergrund geladen und dann eingeblendet.
    const layers = [new Image(), new Image()];
    for (const img of layers) {
      img.alt = '';
      img.decoding = 'async';
      root.append(img);
    }
    const interval = Math.min(Math.max(Number(cfg.interval) || 30, 5), 3600) * 1000;
    let queue = [];
    let last = -1;
    let front = 0;
    let shownAt = 0;
    let loading = false;
    let everShown = false;

    const pick = () => {
      if (!queue.length) {
        queue = photos.map((_, i) => i);
        if (cfg.order === 'random') {
          for (let i = queue.length - 1; i > 0; i--) {
            const j = Math.floor(Math.random() * (i + 1));
            [queue[i], queue[j]] = [queue[j], queue[i]];
          }
          // Nicht dasselbe Foto zweimal hintereinander zeigen.
          if (queue.length > 1 && queue[0] === last) queue.push(queue.shift());
        }
      }
      last = queue.shift();
      return photos[last];
    };

    const show = () => {
      if (loading) return;
      loading = true;
      const img = layers[1 - front];
      img.onload = () => {
        layers[front].classList.remove('is-shown');
        img.classList.add('is-shown');
        front = 1 - front;
        shownAt = Date.now();
        everShown = true;
        loading = false;
      };
      img.onerror = () => {
        // Fehlende Datei: nach kurzer Pause das nächste Foto versuchen.
        shownAt = Date.now() - interval + 3000;
        loading = false;
      };
      img.src = `/media/${encodeURIComponent(pick())}`;
    };
    show();

    return {
      tick(now) {
        if ((photos.length > 1 || !everShown) && now - shownAt >= interval) show();
      },
    };
  }

  // ------------------------------------------------------------------ Text

  function textView(body, widget) {
    const cfg = widget.config || {};
    const pick = (value, allowed, fallback) => (allowed.includes(value) ? value : fallback);
    const root = document.createElement('div');
    root.className = `text size-${pick(cfg.size, ['s', 'm', 'l', 'xl'], 'm')} align-${pick(cfg.align, ['left', 'center', 'right'], 'left')}`;
    root.textContent = cfg.text || '';
    body.append(root);
    return {};
  }

  // -------------------------------------------------------------- Webseite

  function webpageView(body, widget) {
    const cfg = widget.config || {};
    const root = document.createElement('div');
    root.className = 'webpage';
    body.append(root);
    if (!/^https?:\/\//i.test(cfg.url || '')) {
      root.innerHTML = `<div class="w-note">${t('Noch keine Adresse')}</div>`;
      return {};
    }
    const zoom = Math.min(Math.max(Number(cfg.zoom) || 100, 25), 300) / 100;
    const frame = document.createElement('iframe');
    frame.title = widget.title || t('Webseite');
    // Ohne „allow-top-navigation“ kann die eingebettete Seite das Display nicht wegnavigieren.
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin allow-forms');
    frame.referrerPolicy = 'no-referrer';
    frame.loading = 'eager';
    // Ein Display hat keine Maus; Rollbalken würden nur stören.
    frame.setAttribute('scrolling', 'no');
    frame.style.width = `${100 / zoom}%`;
    frame.style.height = `${100 / zoom}%`;
    frame.style.transform = `scale(${zoom})`;
    frame.src = cfg.url;
    root.append(frame);

    const every = Math.min(Math.max(Number(cfg.reload) || 0, 0), 1440) * 60000;
    let loadedAt = Date.now();
    return {
      tick(now) {
        if (!every || now - loadedAt < every) return;
        loadedAt = now;
        // Ein fremder Ursprung lässt kein reload() zu; die Adresse neu zu setzen lädt ebenfalls.
        frame.src = cfg.url;
      },
    };
  }

  // ------------------------------------------------------------ RSS / Atom

  function feedView(body, widget) {
    const cfg = widget.config || {};
    const single = cfg.view === 'single';
    const root = document.createElement('div');
    root.className = `feed ${single ? 'feed-single' : 'feed-list'}`;
    body.append(root);
    const relative = new Intl.RelativeTimeFormat(LOCALE, { numeric: 'auto', style: 'short' });
    const age = (iso, now) => {
      const at = Date.parse(iso);
      if (!Number.isFinite(at)) return '';
      const minutes = Math.round((at - now) / 60000);
      if (Math.abs(minutes) < 60) return relative.format(minutes, 'minute');
      const hours = Math.round(minutes / 60);
      return Math.abs(hours) < 24 ? relative.format(hours, 'hour') : relative.format(Math.round(hours / 24), 'day');
    };
    const interval = Math.min(Math.max(Number(cfg.interval) || 15, 5), 600) * 1000;
    let payload = null;
    let index = 0;
    let shownAt = 0;
    let minute = -1;

    const render = (now) => {
      minute = Math.floor(now / 60000);
      const items = Array.isArray(payload?.items) ? payload.items : [];
      if (!items.length) {
        root.innerHTML = `<div class="w-note">${t('Keine Meldungen')}</div>`;
        return;
      }
      const shown = single ? [items[index % items.length]] : items;
      root.innerHTML = shown
        .map((item) => {
          const meta = [
            cfg.show_source ? payload.title : '',
            cfg.show_date !== false && item.published ? age(item.published, now) : '',
          ].filter(Boolean);
          return `<article class="feed-item">
              <div class="feed-title">${esc(item.title)}</div>
              ${cfg.show_summary && item.summary ? `<div class="feed-sum">${esc(item.summary)}</div>` : ''}
              ${meta.length ? `<div class="feed-meta">${esc(meta.join(' · '))}</div>` : ''}
            </article>`;
        })
        .join('');
    };

    return {
      update(p) {
        payload = p;
        shownAt = Date.now();
        render(shownAt);
      },
      tick(now) {
        if (!payload) return;
        if (single && now - shownAt >= interval) {
          index += 1;
          shownAt = now;
          render(now);
        } else if (Math.floor(now / 60000) !== minute) {
          // Das Alter der Meldungen („vor 5 Min.“) läuft mit.
          render(now);
        }
      },
    };
  }

  // --------------------------------------------------------------- YouTube

  /** Erkennt Video oder Playlist in einer YouTube-Adresse; entspricht `youtube_target` im Server. */
  function youtubeTarget(raw) {
    const text = String(raw || '').trim();
    const isVideo = (s) => /^[\w-]{11}$/.test(s || '') && s !== 'videoseries';
    if (isVideo(text)) return { video: text };
    let url;
    try {
      url = new URL(text);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(url.protocol)) return null;
    const host = url.hostname.toLowerCase().replace(/^(www|m|music)\./, '');
    const parts = url.pathname.split('/').filter(Boolean);
    let video = '';
    if (host === 'youtu.be') video = parts[0];
    else if (host === 'youtube.com' || host === 'youtube-nocookie.com') {
      if (parts[0] === 'watch') video = url.searchParams.get('v');
      else if (['embed', 'live', 'shorts', 'v'].includes(parts[0])) video = parts[1];
    } else return null;
    if (isVideo(video)) return { video };
    const list = url.searchParams.get('list') || '';
    return /^[\w-]{12,64}$/.test(list) ? { list } : null;
  }

  function youtubeView(body, widget, ctx) {
    const cfg = widget.config || {};
    const root = document.createElement('div');
    root.className = 'webpage youtube';
    body.append(root);
    const target = youtubeTarget(cfg.url);
    if (!target) {
      root.innerHTML = `<div class="w-note">${t('Noch kein Video')}</div>`;
      return {};
    }
    const params = new URLSearchParams({
      // In der Verwaltung soll beim Einrichten nichts losspielen.
      autoplay: ctx.editor ? '0' : '1',
      mute: cfg.muted === false ? '0' : '1',
      controls: cfg.controls ? '1' : '0',
      playsinline: '1',
      rel: '0',
      iv_load_policy: '3',
    });
    if (cfg.loop !== false) {
      params.set('loop', '1');
      // Ein einzelnes Video wiederholt YouTube nur als Playlist aus sich selbst.
      if (target.video) params.set('playlist', target.video);
    }
    if (target.list) params.set('list', target.list);

    const frame = document.createElement('iframe');
    frame.title = widget.title || 'YouTube';
    // Ohne „allow-top-navigation“ kann der Player das Display nicht wegnavigieren.
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin allow-presentation');
    frame.allow = 'autoplay; encrypted-media; picture-in-picture';
    // YouTube verlangt die Herkunft der einbettenden Seite, sonst meldet der Player einen Fehler.
    frame.referrerPolicy = 'strict-origin-when-cross-origin';
    frame.loading = 'eager';
    frame.style.width = '100%';
    frame.style.height = '100%';
    frame.src = `https://www.youtube-nocookie.com/embed/${target.video || 'videoseries'}?${params}`;
    root.append(frame);
    return {};
  }

  const VIEWS = {
    feed: feedView,
    youtube: youtubeView,
    webpage: webpageView,
    clock: clockView,
    weather: weatherView,
    calendar: calendarView,
    rest_json: restView,
    tasks: tasksView,
    homeassistant: homeAssistantView,
    photos: photosView,
    text: textView,
  };

  // ----------------------------------------------------------------- Bühne

  /** Setzt ein Element auf seine Rasterposition. */
  function place(el, rect) {
    el.style.gridColumn = `${rect.grid_x + 1} / span ${rect.grid_w}`;
    el.style.gridRow = `${rect.grid_y + 1} / span ${rect.grid_h}`;
  }

  class Stage {
    /**
     * @param {HTMLElement} el
     * @param {{editor?: boolean, onWidget?: (el: HTMLElement, id: number) => void}} opts
     */
    constructor(el, opts = {}) {
      this.el = el;
      this.opts = opts;
      this.items = new Map();
      this.data = {};
      this.state = null;

      el.classList.add('stage');
      el.classList.toggle('editor', !!opts.editor);
      this.grid = document.createElement('div');
      this.grid.className = 'grid';
      this.overlay = document.createElement('div');
      this.overlay.className = 'setup';
      this.overlay.hidden = true;
      // Schwarze Ebene über allem; ihre Deckkraft dunkelt das Display nachts ab.
      this.night = document.createElement('div');
      this.night.className = 'night';
      // Hintergrundbild und Bildnachweis liegen hinter dem Raster.
      this.backdrop = document.createElement('div');
      this.backdrop.className = 'backdrop';
      this.credit = document.createElement('div');
      this.credit.className = 'bg-credit';
      this.bgUrl = '';
      el.append(this.backdrop, this.credit, this.grid, this.overlay, this.night);
      this.minute = Math.floor(Date.now() / 60000);
      this.shiftStep = 0;
      /** Angezeigte Seite (ab 0) und der Zeitpunkt, seit dem sie steht. */
      this.page = 0;
      this.pageSince = Date.now();

      this.measure();
      new ResizeObserver(() => this.measure()).observe(el);
      setInterval(() => {
        const now = Date.now();
        for (const item of this.items.values()) item.view.tick?.(now);
        this.rotate(now);
        const minute = Math.floor(now / 60000);
        if (minute !== this.minute) {
          this.minute = minute;
          this.updateNight(now);
          this.shiftPixels(true);
        }
      }, 1000);
    }

    /** Dunkelt das Display ab, wenn die aktuelle Uhrzeit im Nachtfenster liegt. */
    updateNight(now = Date.now()) {
      const theme = this.state?.display.theme;
      let darkness = 0;
      const active = theme && !this.opts.editor && ['dim', 'black'].includes(theme.night_mode);
      if (active && isNight(theme, this.state.settings?.timezone, now)) {
        const brightness = Math.min(Math.max(Number(theme.night_brightness) || 0.3, 0.05), 1);
        darkness = theme.night_mode === 'black' ? 1 : 1 - brightness;
      }
      this.night.style.opacity = darkness;
      this.el.classList.toggle('is-night', darkness > 0);
    }

    /** Einbrennschutz: versetzt den Inhalt um wenige Pixel; `advance` geht einen Schritt weiter. */
    shiftPixels(advance) {
      const enabled = !this.opts.editor && this.state?.display.theme.pixel_shift;
      if (!enabled) {
        this.shiftStep = 0;
        this.grid.style.transform = '';
        return;
      }
      if (advance) this.shiftStep = (this.shiftStep + 1) % PIXEL_SHIFT.length;
      const [x, y] = PIXEL_SHIFT[this.shiftStep];
      this.grid.style.transform = `translate(${x}px, ${y}px)`;
    }

    /** Setzt das Hintergrundbild; ein neues Bild wird erst geladen und dann eingeblendet. */
    setBackground(background, theme) {
      const url = background?.url || '';
      const dim = Math.min(Math.max(Number(theme.bg_dim ?? 0.45) || 0, 0), 0.9);
      this.backdrop.style.setProperty('--dim', dim);
      this.credit.textContent = url && theme.bg_credit !== false ? background.credit || '' : '';
      this.el.classList.toggle('has-backdrop', !!url);
      if (url === this.bgUrl) return;
      this.bgUrl = url;
      if (!url) {
        this.backdrop.style.opacity = 0;
        return;
      }
      const image = new Image();
      image.onload = () => {
        // Inzwischen kann schon ein anderes Bild gewählt sein.
        if (this.bgUrl !== url) return;
        this.backdrop.style.backgroundImage = `url("${url}")`;
        this.backdrop.style.opacity = 1;
      };
      image.src = url;
    }

    /** Zeigt eine Seite; Widgets der anderen Seiten werden ausgeblendet. */
    showPage(page) {
      this.page = page;
      this.pageSince = Date.now();
      for (const item of this.items.values()) {
        item.el.classList.toggle('is-offpage', (item.widget.page || 0) !== page);
      }
    }

    /** Die nächste Seite nach `page`, auf der etwas liegt; `page` selbst, wenn es keine andere gibt. */
    nextPage(page) {
      const pages = Math.max(1, Number(this.state?.display.theme.pages) || 1);
      const used = new Set([...this.items.values()].map((item) => item.widget.page || 0));
      for (let step = 1; step <= pages; step++) {
        const candidate = (page + step) % pages;
        if (used.has(candidate)) return candidate;
      }
      return page;
    }

    /** Blättert auf dem Display weiter, sobald die Seite lange genug stand. Der Editor blättert nicht. */
    rotate(now) {
      const theme = this.state?.display.theme;
      if (this.opts.editor || !theme || (Number(theme.pages) || 1) < 2) return;
      const interval = Math.min(Math.max(Number(theme.page_interval) || 30, 5), 3600) * 1000;
      if (now - this.pageSince < interval) return;
      const next = this.nextPage(this.page);
      if (next === this.page) this.pageSince = now;
      else this.showPage(next);
    }

    /** Eine „Einheit“ ist ein Hundertstel der Bühnenbreite; alle Größen leiten sich davon ab. */
    measure() {
      this.el.style.setProperty('--unit', `${this.el.clientWidth / 100}px`);
    }

    clear() {
      for (const item of this.items.values()) item.el.remove();
      this.items.clear();
    }

    apply(state) {
      this.state = state;
      this.data = state.data || {};
      const theme = state.display.theme;
      const style = this.el.style;
      style.setProperty('--bg', theme.background);
      style.setProperty('--fg', theme.text_color);
      style.setProperty('--accent', theme.accent);
      style.setProperty('--font', FONTS[theme.font_family] || FONTS.inter);
      style.setProperty('--scale', theme.scale);
      style.setProperty('--cols', state.display.grid_cols);
      style.setProperty('--rows', theme.grid_rows);
      this.updateNight();
      this.shiftPixels(false);
      this.setBackground(state.background, theme);

      const ctx = { settings: state.settings || {}, editor: !!this.opts.editor };
      const widgets = state.widgets.filter((w) => this.opts.editor || w.enabled);
      const seen = new Set();

      for (const widget of widgets) {
        seen.add(widget.id);
        let item = this.items.get(widget.id);
        if (!item) {
          const el = document.createElement('section');
          el.innerHTML = '<header class="w-title"></header><div class="w-body"></div><div class="w-note" hidden></div>';
          item = { el, title: el.children[0], body: el.children[1], note: el.children[2], view: {}, signature: '' };
          this.items.set(widget.id, item);
          this.grid.append(el);
          this.opts.onWidget?.(el, widget.id);
        }
        // Die Ansicht wird nur neu aufgebaut, wenn sich etwas Sichtbares geändert hat.
        const signature = JSON.stringify([widget.widget_type, widget.title, widget.config, ctx.settings]);
        if (signature !== item.signature) {
          item.signature = signature;
          item.el.className = `widget w-${widget.widget_type}`;
          // Eigene Schrift des Widgets; leer übernimmt es die des Displays.
          item.el.style.fontFamily = FONTS[widget.config?.font] || '';
          item.title.textContent = widget.title;
          item.title.hidden = !widget.title;
          item.body.innerHTML = '';
          item.view = (VIEWS[widget.widget_type] || unknownView)(item.body, widget, ctx);
        }
        item.widget = widget;
        item.el.classList.toggle('is-disabled', !widget.enabled);
        place(item.el, widget);
        this.renderData(item);
      }

      for (const [id, item] of this.items) {
        if (!seen.has(id)) {
          item.el.remove();
          this.items.delete(id);
        }
      }

      // Die Seite bleibt stehen, solange es sie noch gibt und auf dem Display etwas darauf liegt.
      const pages = Math.max(1, Number(theme.pages) || 1);
      let page = this.page < pages ? this.page : 0;
      const hasWidgets = (p) => widgets.some((w) => (w.page || 0) === p);
      if (!this.opts.editor && !hasWidgets(page)) page = this.nextPage(page);
      if (page !== this.page) this.showPage(page);
      else for (const item of this.items.values()) item.el.classList.toggle('is-offpage', (item.widget.page || 0) !== page);

      const empty = !this.opts.editor && widgets.length === 0;
      if (empty) this.showSetup(t('Dieses Display ist noch leer'), state.setup);
      else this.overlay.hidden = true;
    }

    setData(widgetId, entry) {
      this.data[widgetId] = entry;
      const item = this.items.get(widgetId);
      if (item) this.renderData(item);
    }

    renderData(item) {
      if (!item.widget.polls) return;
      const entry = this.data[item.widget.id] || {};
      const hasData = entry.payload !== null && entry.payload !== undefined;
      item.body.hidden = !hasData;
      item.note.hidden = hasData;
      item.el.classList.toggle('is-stale', hasData && !!entry.last_error);
      if (hasData) {
        item.view.update?.(entry.payload);
      } else {
        item.note.textContent = translate(entry.last_error) || t('Daten werden geladen …');
        item.note.classList.toggle('is-error', !!entry.last_error);
      }
    }

    showSetup(headline, setup = {}) {
      this.overlay.hidden = false;
      // Der QR-Code stammt vom eigenen Server und wird dort als SVG erzeugt.
      this.overlay.innerHTML = `
        <div class="setup-card">
          <div class="setup-brand">Lumi<span>core</span></div>
          <div class="setup-headline">${esc(headline)}</div>
          <div class="setup-qr">${setup.qr_svg || ''}</div>
          <div class="setup-hint">${t('Code scannen oder im Browser öffnen, um das Display einzurichten')}</div>
          <div class="setup-url">${esc(setup.admin_url)}</div>
        </div>`;
    }
  }

  // ------------------------------------------------------------- WebSocket

  /** Hält die Verbindung zu einem Display-Kanal offen und verbindet sich bei Abbruch neu. */
  function connect(slug, onMessage, onStatus) {
    let socket;
    let timer;
    let closed = false;
    let delay = 1000;

    const open = () => {
      const scheme = location.protocol === 'https:' ? 'wss' : 'ws';
      socket = new WebSocket(`${scheme}://${location.host}/ws/display/${encodeURIComponent(slug)}`);
      socket.onopen = () => {
        delay = 1000;
        onStatus?.(true);
      };
      socket.onmessage = (event) => {
        let message;
        try {
          message = JSON.parse(event.data);
        } catch {
          return;
        }
        onMessage(message);
      };
      socket.onerror = () => socket.close();
      socket.onclose = () => {
        onStatus?.(false);
        if (closed) return;
        timer = setTimeout(open, delay);
        delay = Math.min(delay * 1.7, 10000);
      };
    };
    open();

    return {
      close() {
        closed = true;
        clearTimeout(timer);
        socket.close();
      },
    };
  }

  function startDisplay(el, offlineEl) {
    const match = location.pathname.match(/^\/display\/([^/]+)/);
    const slug = match ? decodeURIComponent(match[1]) : 'default';
    const stage = new Stage(el);
    window.I18N.apply(document.body);
    let bootId = null;
    let offlineTimer;

    connect(
      slug,
      (msg) => {
        switch (msg.type) {
          case 'state':
            // Nach einem Server-Neustart (z. B. Update) die Seite samt Assets neu laden.
            if (bootId && bootId !== msg.boot_id) return location.reload();
            bootId = msg.boot_id;
            // Lädt die Seite neu, wenn in der Verwaltung eine andere Sprache gewählt wurde.
            window.I18N.sync(msg.settings?.language);
            stage.apply(msg);
            break;
          case 'data':
            stage.setData(msg.widget_id, msg.entry);
            break;
          case 'reload':
            location.reload();
            break;
          case 'missing':
          case 'gone':
            stage.clear();
            stage.showSetup(t('Das Display „{0}“ gibt es nicht', slug), msg.setup);
            break;
        }
      },
      (online) => {
        clearTimeout(offlineTimer);
        if (online) offlineEl.hidden = true;
        else offlineTimer = setTimeout(() => (offlineEl.hidden = false), 8000);
      },
    );
  }

  window.Lumicore = { Stage, connect, startDisplay, place, esc };
})();
