// Lumicore – Verwaltung: Displays, Raster-Editor und Widget-Einstellungen.
(() => {
  'use strict';

  const { Stage, connect, place, esc } = window.Lumicore;
  // `tr` setzt Texte zusammen; alles Übrige übersetzt I18N.watch() beim Einfügen in die Seite.
  const { t: tr, translate, locale: LOCALE } = window.I18N;
  window.I18N.watch();
  const $ = (selector, root = document) => root.querySelector(selector);

  const S = {
    meta: null,
    settings: null,
    displays: [],
    /** Verbundene Konten (CalDAV, Microsoft), ohne Zugangsdaten. */
    accounts: [],
    display: null,
    widgets: [],
    selected: null,
    /** Seite des Displays, die der Editor gerade zeigt (ab 0). */
    page: 0,
    selectAfter: null,
    connection: null,
    dragging: false,
    pending: null,
    /** Das offene Formular enthält Änderungen, die noch nicht gespeichert sind. */
    dirty: false,
    /** Speichert das offene Formular; liefert `true` bei Erfolg. */
    save: null,
    /** Anzahl laufender Layout-Änderungen; solange sie laufen, warten neue Zustände. */
    busy: 0,
    queue: Promise.resolve(),
  };

  const RESOLUTIONS = [
    [1920, 1080, 'Full HD · 1920 × 1080'],
    [2560, 1440, 'QHD · 2560 × 1440'],
    [3840, 2160, '4K · 3840 × 2160'],
    [1280, 800, 'Tablet · 1280 × 800'],
    [1024, 600, '7-Zoll-Panel · 1024 × 600'],
  ];
  const BACKGROUNDS = { '#000000': 'Mirror-Black (OLED, Spionspiegel)', '#0f172a': 'Slate (normales Display)' };
  const FONT_LABELS = { inter: 'Inter (Standard)', roboto: 'Roboto', serif: 'Source Serif', mono: 'JetBrains Mono' };

  const stage = new Stage($('#stage'), { editor: true, onWidget: decorate });
  const panel = $('#panel');

  // ------------------------------------------------------------------ API

  async function api(method, path, body) {
    // Dateien (Fotos) gehen unverändert als Anfragekörper hinaus, alles andere als JSON.
    const raw = body instanceof Blob;
    const response = await fetch(`/api${path}`, {
      method,
      headers: body === undefined ? {} : { 'Content-Type': raw ? body.type || 'application/octet-stream' : 'application/json' },
      body: body === undefined || raw ? body : JSON.stringify(body),
    });
    if (response.status === 204) return null;
    if (response.status === 401) {
      // Die Anmeldung ist abgelaufen: Der Server zeigt beim Neuladen die Anmeldeseite.
      S.dirty = false;
      location.reload();
      throw new Error(tr('Anmeldung erforderlich'));
    }
    const data = await response.json().catch(() => null);
    if (!response.ok) throw new Error(translate(data?.error) || tr('Anfrage fehlgeschlagen (HTTP {0})', response.status));
    return data;
  }

  let toastTimer;
  function toast(message, isError = false) {
    const el = $('#toast');
    el.textContent = message;
    el.classList.toggle('is-error', isError);
    // Als Popover liegt der Hinweis über geöffneten Dialogen; erneutes Öffnen holt ihn nach vorn.
    if (el.matches(':popover-open')) el.hidePopover();
    el.showPopover();
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.hidePopover(), isError ? 6000 : 2500);
  }

  /** Führt eine Aktion aus und zeigt Fehler als Hinweis an. */
  async function attempt(action, success) {
    try {
      const result = await action();
      if (success) toast(success);
      return result;
    } catch (error) {
      toast(error.message, true);
      return undefined;
    }
  }

  const confirmDialog = $('#confirm-dialog');
  confirmDialog.addEventListener('click', (event) => {
    const choice = event.target.closest('[data-choice]')?.dataset.choice;
    if (choice) confirmDialog.close(choice);
  });

  /** Rückfrage in einem Dialog der Seite; `okLabel` beschriftet den bestätigenden Knopf. */
  function ask(message, okLabel) {
    return new Promise((resolve) => {
      $('#confirm-text').textContent = message;
      $('#confirm-ok').textContent = tr(okLabel);
      confirmDialog.returnValue = '';
      confirmDialog.addEventListener('close', () => resolve(confirmDialog.returnValue === 'ok'), { once: true });
      confirmDialog.showModal();
    });
  }

  /** Der Hinweis zu einer ungültigen Eingabe, oder `''`, wenn das Feld in Ordnung ist. */
  function fieldError(el) {
    const v = el.validity;
    if (v.valid) return '';
    if (v.valueMissing) return tr('Bitte dieses Feld ausfüllen.');
    if (v.badInput) return tr(el.type === 'number' ? 'Bitte eine Zahl eingeben.' : 'Bitte einen gültigen Wert eingeben.');
    if (v.typeMismatch && el.type === 'url') return tr('Bitte eine vollständige Adresse eingeben, z. B. https://example.org.');
    if (v.rangeUnderflow) return tr('Der Wert muss mindestens {0} sein.', el.min);
    if (v.rangeOverflow) return tr('Der Wert darf höchstens {0} sein.', el.max);
    if (v.stepMismatch && Number(el.step || 1) === 1) return tr('Bitte eine ganze Zahl eingeben.');
    if (v.patternMismatch && el.dataset.hint) return tr(el.dataset.hint);
    return tr('Bitte einen gültigen Wert eingeben.');
  }

  function clearFieldError(el) {
    if (!el.hasAttribute?.('aria-invalid')) return;
    el.removeAttribute('aria-invalid');
    const id = el.getAttribute('aria-errormessage');
    el.removeAttribute('aria-errormessage');
    if (id) document.getElementById(id)?.remove();
  }
  document.addEventListener('input', (event) => clearFieldError(event.target));
  document.addEventListener('change', (event) => clearFieldError(event.target));

  let errorCount = 0;
  /**
   * Prüft die Eingaben eines Formulars und schreibt Hinweise unter die betroffenen Felder.
   * Ersetzt die Sprechblasen des Browsers, die dessen Sprache und Aussehen folgen.
   */
  function validate(form) {
    let first = null;
    let firstMessage = '';
    for (const el of form.elements) {
      if (!el.willValidate) continue;
      clearFieldError(el);
      // Ausgeblendete Felder gehören zu einer nicht gewählten Variante.
      if (el.closest('[hidden]')) continue;
      const message = fieldError(el);
      if (!message) continue;
      const note = document.createElement('small');
      note.className = 'field-error';
      note.id = `field-error-${++errorCount}`;
      note.textContent = message;
      (el.closest('.field') || el.parentElement).append(note);
      el.setAttribute('aria-invalid', 'true');
      el.setAttribute('aria-errormessage', note.id);
      if (!first) {
        first = el;
        firstMessage = message;
      }
    }
    if (!first) return true;
    const fold = first.closest('details');
    if (fold) fold.open = true;
    first.focus();
    // Für Screenreader: Feldname und Hinweis ansagen.
    const label = first.closest('.field')?.querySelector('span')?.textContent || '';
    $('#live').textContent = label ? `${label}: ${firstMessage}` : firstMessage;
    return false;
  }

  const kindOf = (type) => S.meta.widget_types.find((k) => k.type === type);

  // ------------------------------------------------------------- Displays

  async function loadDisplays() {
    S.displays = await api('GET', '/displays');
  }

  function selectDisplay(id) {
    const display = S.displays.find((d) => d.id === id) || S.displays[0];
    if (!display) return;
    S.display = display;
    S.selected = null;
    S.page = 0;
    S.pending = null;
    S.widgets = [];
    S.connection?.close();
    stage.clear();
    sizeStage();
    S.connection = connect(display.slug, onMessage);
    history.replaceState(null, '', `#${display.slug}`);
    renderTabs();
    renderPanel();
  }

  function renderTabs() {
    $('#tabs').innerHTML = S.displays
      .map((d) => `<button type="button" class="tab${d.id === S.display?.id ? ' is-active' : ''}" data-id="${d.id}" translate="no">${esc(d.name)}</button>`)
      .join('');
    if (S.display) $('#open-display').href = `/display/${encodeURIComponent(S.display.slug)}`;
  }

  $('#tabs').addEventListener('click', async (event) => {
    const tab = event.target.closest('.tab');
    if (!tab) return;
    const id = Number(tab.dataset.id);
    if (id !== S.display?.id && (await confirmLeave())) selectDisplay(id);
  });

  $('#add-display').addEventListener('click', async () => {
    if (!(await confirmLeave())) return;
    let n = S.displays.length + 1;
    while (S.displays.some((d) => d.slug === `display-${n}`)) n += 1;
    const created = await attempt(() => api('POST', '/displays', { name: `Display ${n}`, slug: `display-${n}` }));
    if (!created) return;
    await loadDisplays();
    selectDisplay(created.id);
    toast('Display angelegt');
  });

  function sizeStage() {
    const { width, height } = S.display.theme;
    const el = stage.el;
    el.style.aspectRatio = `${width} / ${height}`;
    // Hochformat-Displays sollen den Editor nicht über die Fensterhöhe hinaus strecken.
    el.style.maxWidth = `calc((100vh - 200px) * ${width / height})`;
  }

  // ------------------------------------------------------- Live-Zustand

  function onMessage(message) {
    if (message.type === 'state') {
      if (S.dragging || S.busy) S.pending = message;
      else applyState(message);
    } else if (message.type === 'data') {
      stage.setData(message.widget_id, message.entry);
      const widget = S.widgets.find((w) => w.id === message.widget_id);
      if (widget) widget.status = { updated_at: message.entry.updated_at, last_error: message.entry.last_error };
      if (S.selected === message.widget_id) renderStatus();
    } else if (message.type === 'missing' || message.type === 'gone') {
      // Das Display wurde umbenannt oder gelöscht: Liste neu laden.
      const id = S.display?.id;
      loadDisplays().then(() => selectDisplay(id));
    }
  }

  async function applyState(message) {
    const display = message.display;
    if (display.id !== S.display?.id) return;
    const index = S.displays.findIndex((d) => d.id === display.id);
    if (index >= 0) S.displays[index] = display;
    S.display = display;
    sizeStage();
    stage.apply(message);
    // Der Editor bleibt auf seiner Seite, auch wenn ein neuer Zustand eintrifft.
    showPage(S.page);
    drawCells();
    for (const item of stage.items.values()) describe(item);
    syncLayoutFields();
    renderTabs();

    const widgets = await attempt(() => api('GET', `/displays/${display.id}/widgets`));
    if (!widgets || display.id !== S.display?.id) return;
    S.widgets = widgets;
    if (S.selectAfter) {
      S.selected = S.selectAfter;
      S.selectAfter = null;
      renderPanel();
    } else if (S.selected && !widgets.some((w) => w.id === S.selected)) {
      S.selected = null;
      renderPanel();
    }
    markSelection();
  }

  function flushPending() {
    if (S.dragging || S.busy) return;
    const message = S.pending;
    S.pending = null;
    if (message) applyState(message);
  }

  /** Zeichnet die leeren Rasterzellen hinter den Widgets. */
  function drawCells() {
    const cols = S.display.grid_cols;
    const rows = S.display.theme.grid_rows;
    const key = `${cols}x${rows}`;
    if (stage.grid.dataset.cells === key) return;
    stage.grid.querySelectorAll('.cell').forEach((cell) => cell.remove());
    const fragment = document.createDocumentFragment();
    for (let y = 0; y < rows; y += 1) {
      for (let x = 0; x < cols; x += 1) {
        const cell = document.createElement('div');
        cell.className = 'cell';
        cell.style.gridColumn = x + 1;
        cell.style.gridRow = y + 1;
        fragment.append(cell);
      }
    }
    stage.grid.prepend(fragment);
    stage.grid.dataset.cells = key;
  }

  function markSelection() {
    for (const [id, item] of stage.items) {
      item.el.classList.toggle('is-selected', id === S.selected);
      item.el.setAttribute('aria-pressed', String(id === S.selected));
    }
  }

  async function select(id) {
    if (id === S.selected || !(await confirmLeave())) return;
    S.selected = id;
    markSelection();
    renderPanel();
  }

  // ------------------------------------------- Ungespeicherte Änderungen

  function setDirty(dirty) {
    S.dirty = dirty;
    const note = $('#dirty-note');
    if (note) note.hidden = !dirty;
  }

  // Felder mit data-live (Position und Größe) wirken sofort und zählen nicht als ungespeichert.
  const trackDirty = (event) => {
    if (event.target.closest('form') && !event.target.closest('[data-live]')) setDirty(true);
  };
  panel.addEventListener('input', trackDirty);
  panel.addEventListener('change', trackDirty);

  const unsavedDialog = $('#unsaved-dialog');
  unsavedDialog.addEventListener('click', (event) => {
    const choice = event.target.closest('[data-choice]')?.dataset.choice;
    if (choice) unsavedDialog.close(choice);
  });

  /**
   * Fragt vor dem Verlassen eines geänderten Formulars nach.
   * Liefert `true`, wenn fortgefahren werden darf.
   */
  async function confirmLeave() {
    if (!S.dirty) return true;
    const choice = await new Promise((resolve) => {
      unsavedDialog.returnValue = '';
      unsavedDialog.addEventListener('close', () => resolve(unsavedDialog.returnValue || 'cancel'), { once: true });
      unsavedDialog.showModal();
    });
    if (choice === 'discard') {
      setDirty(false);
      return true;
    }
    if (choice === 'save') return (await S.save?.()) === true;
    return false;
  }

  // ------------------------------------------------- Position und Größe

  const LAYOUT_KEYS = ['grid_x', 'grid_y', 'grid_w', 'grid_h'];
  const rectOf = (widget) => Object.fromEntries(LAYOUT_KEYS.map((key) => [key, widget[key]]));

  function label(widget) {
    const kind = kindOf(widget.widget_type);
    const title = widget.title ? ` „${widget.title}“` : '';
    const hidden = widget.enabled ? '' : tr(', ausgeblendet');
    const name = `${tr(kind?.name || widget.widget_type)}${title}`;
    return tr('{0}: Spalte {1}, Zeile {2}, {3} breit, {4} hoch', name, widget.grid_x + 1, widget.grid_y + 1, widget.grid_w, widget.grid_h) + hidden;
  }

  function describe(item) {
    item.el.setAttribute('aria-label', label(item.widget));
  }

  /** Prüft, ob ein Rechteck im Raster liegt und die Mindestgröße des Widgets einhält. */
  function fits(widget, rect) {
    const kind = kindOf(widget.widget_type) || { min_w: 1, min_h: 1 };
    return (
      rect.grid_x >= 0 &&
      rect.grid_y >= 0 &&
      rect.grid_w >= Math.min(kind.min_w, widget.grid_w) &&
      rect.grid_h >= Math.min(kind.min_h, widget.grid_h) &&
      rect.grid_x + rect.grid_w <= S.display.grid_cols &&
      rect.grid_y + rect.grid_h <= S.display.theme.grid_rows
    );
  }

  /**
   * Ändert Position oder Größe eines Widgets. Änderungen laufen nacheinander, damit
   * schnelle Tastendrücke aufeinander aufbauen. `compute` erhält den aktuellen Stand
   * und liefert das neue Rechteck oder `null`, wenn nichts geschehen soll.
   */
  function queueLayout(id, compute) {
    S.busy += 1;
    S.queue = S.queue
      .then(async () => {
        const item = stage.items.get(id);
        if (!item) return;
        const before = item.widget;
        const rect = compute(before);
        if (!rect || LAYOUT_KEYS.every((key) => rect[key] === before[key])) return;
        const show = (widget) => {
          item.widget = widget;
          place(item.el, widget);
          describe(item);
          syncLayoutFields();
        };
        show({ ...before, ...rect });
        const saved = await attempt(async () => {
          await api('PUT', `/displays/${S.display.id}/layout`, [{ id, ...rect }]);
          return true;
        });
        if (saved) $('#live').textContent = label(item.widget);
        else show(before);
      })
      .finally(() => {
        S.busy -= 1;
        flushPending();
      });
  }

  /** Hält die Felder „Position und Größe“ im Panel auf dem Stand der Bühne. */
  function syncLayoutFields(force = false) {
    const form = $('#widget-form');
    const item = stage.items.get(S.selected);
    if (!form || !item || !form.elements['lay.x']) return;
    const w = item.widget;
    const cols = S.display.grid_cols;
    const rows = S.display.theme.grid_rows;
    const set = (name, value, max) => {
      const input = form.elements[name];
      // Ein Feld, in dem gerade getippt wird, bleibt unangetastet.
      if (force || document.activeElement !== input) input.value = value;
      input.max = max;
    };
    set('lay.x', w.grid_x + 1, cols);
    set('lay.y', w.grid_y + 1, rows);
    set('lay.w', w.grid_w, cols);
    set('lay.h', w.grid_h, rows);
  }

  const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

  function onWidgetKey(event, id) {
    if (event.target !== event.currentTarget) return;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      select(id);
      return;
    }
    const delta = ARROWS[event.key];
    if (!delta) return;
    event.preventDefault();
    const resize = event.shiftKey;
    queueLayout(id, (widget) => {
      const rect = rectOf(widget);
      rect[resize ? 'grid_w' : 'grid_x'] += delta[0];
      rect[resize ? 'grid_h' : 'grid_y'] += delta[1];
      if (!fits(widget, rect)) return null;
      if (collides(id, rect)) {
        toast('Dort liegt bereits ein Widget', true);
        return null;
      }
      return rect;
    });
  }

  stage.grid.addEventListener('pointerdown', (event) => {
    if (event.target.classList.contains('cell') || event.target === stage.grid) select(null);
  });

  // ------------------------------------------------------ Ziehen & Größe

  function decorate(el, id) {
    const handle = document.createElement('div');
    handle.className = 'handle';
    handle.title = tr('Größe ändern');
    // Für Tastatur und Screenreader gibt es Pfeiltasten und die Felder im Panel.
    handle.setAttribute('aria-hidden', 'true');
    el.append(handle);
    el.tabIndex = 0;
    el.setAttribute('role', 'button');
    el.setAttribute('aria-describedby', 'editor-hint');
    el.addEventListener('pointerdown', (event) => beginDrag(event, id, event.target === handle ? 'resize' : 'move'));
    el.addEventListener('keydown', (event) => onWidgetKey(event, id));
  }

  function collides(id, rect) {
    const page = stage.items.get(id)?.widget.page || 0;
    for (const [otherId, item] of stage.items) {
      if (otherId === id) continue;
      const o = item.widget;
      // Widgets auf anderen Seiten belegen keinen Platz auf dieser.
      if ((o.page || 0) !== page) continue;
      if (
        rect.grid_x < o.grid_x + o.grid_w &&
        o.grid_x < rect.grid_x + rect.grid_w &&
        rect.grid_y < o.grid_y + o.grid_h &&
        o.grid_y < rect.grid_y + rect.grid_h
      ) {
        return true;
      }
    }
    return false;
  }

  const clamp = (value, min, max) => Math.min(Math.max(value, min), max);

  function beginDrag(event, id, mode) {
    if (event.button > 0 || S.dragging) return;
    const item = stage.items.get(id);
    if (!item) return;
    event.preventDefault();
    item.el.focus({ preventScroll: true });

    const el = item.el;
    const widget = item.widget;
    const kind = kindOf(widget.widget_type) || { min_w: 1, min_h: 1 };
    const cols = S.display.grid_cols;
    const rows = S.display.theme.grid_rows;
    const box = stage.grid.getBoundingClientRect();
    const cellW = box.width / cols;
    const cellH = box.height / rows;
    const origin = { x: event.clientX, y: event.clientY };
    const rect = { grid_x: widget.grid_x, grid_y: widget.grid_y, grid_w: widget.grid_w, grid_h: widget.grid_h };
    let moved = false;

    S.dragging = true;
    try {
      el.setPointerCapture(event.pointerId);
    } catch {
      // Ohne Pointer-Capture funktioniert das Ziehen weiter, solange der Zeiger über dem Widget bleibt.
    }

    const onMove = (ev) => {
      const dx = ev.clientX - origin.x;
      const dy = ev.clientY - origin.y;
      if (!moved && Math.abs(dx) + Math.abs(dy) < 5) return;
      moved = true;
      const stepX = Math.round(dx / cellW);
      const stepY = Math.round(dy / cellH);
      if (mode === 'move') {
        rect.grid_x = clamp(widget.grid_x + stepX, 0, cols - widget.grid_w);
        rect.grid_y = clamp(widget.grid_y + stepY, 0, rows - widget.grid_h);
      } else {
        rect.grid_w = clamp(widget.grid_w + stepX, Math.min(kind.min_w, widget.grid_w), cols - widget.grid_x);
        rect.grid_h = clamp(widget.grid_h + stepY, Math.min(kind.min_h, widget.grid_h), rows - widget.grid_y);
      }
      place(el, rect);
      el.classList.add('is-dragging');
      el.classList.toggle('is-invalid', collides(id, rect));
    };

    const onEnd = async (ev) => {
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onEnd);
      el.removeEventListener('pointercancel', onEnd);
      if (el.hasPointerCapture(ev.pointerId)) el.releasePointerCapture(ev.pointerId);
      el.classList.remove('is-dragging', 'is-invalid');

      const changed = ['grid_x', 'grid_y', 'grid_w', 'grid_h'].some((key) => rect[key] !== widget[key]);
      if (!moved) {
        select(id);
      } else if (ev.type === 'pointercancel' || !changed || collides(id, rect)) {
        place(el, widget);
        if (changed && ev.type !== 'pointercancel') toast('Dort liegt bereits ein Widget', true);
      } else {
        queueLayout(id, () => ({ ...rect }));
      }
      S.dragging = false;
      flushPending();
    };

    el.addEventListener('pointermove', onMove);
    el.addEventListener('pointerup', onEnd);
    el.addEventListener('pointercancel', onEnd);
  }

  // -------------------------------------------------------------- Palette

  function renderPalette() {
    $('#palette').innerHTML = S.meta.widget_types
      .map((k) => `<button type="button" class="btn" data-type="${esc(k.type)}" title="${esc(k.description)}">+ ${esc(k.name)}</button>`)
      .join('');
  }

  $('#palette').addEventListener('click', async (event) => {
    const button = event.target.closest('[data-type]');
    if (!button || !S.display || !(await confirmLeave())) return;
    const created = await attempt(() =>
      api('POST', `/displays/${S.display.id}/widgets`, { widget_type: button.dataset.type, page: S.page }),
    );
    if (!created) return;
    // Die Auswahl folgt, sobald der neue Zustand per WebSocket eintrifft.
    S.selectAfter = created.id;
  });

  // --------------------------------------------------------------- Seiten

  const MAX_PAGES = 8;
  const pageCount = () => S.display?.theme.pages || 1;

  function renderPages() {
    const count = pageCount();
    const tabs = Array.from(
      { length: count },
      (_, i) => `<button type="button" class="tab${i === S.page ? ' is-active' : ''}" data-page="${i}" aria-pressed="${i === S.page}">Seite ${i + 1}</button>`,
    );
    if (count < MAX_PAGES) tabs.push('<button type="button" class="btn ghost" data-pages="add">+ Seite</button>');
    if (count > 1) tabs.push('<button type="button" class="btn ghost" data-pages="remove">Letzte Seite entfernen</button>');
    $('#pages').innerHTML = tabs.join('');
  }

  /** Ändert die Seitenzahl sofort, unabhängig vom offenen Formular. */
  async function setPageCount(count) {
    const d = S.display;
    const saved = await attempt(() => api('PUT', `/displays/${d.id}`, { name: d.name, slug: d.slug, theme: { ...d.theme, pages: count } }));
    if (!saved) return false;
    S.display = saved;
    const index = S.displays.findIndex((other) => other.id === saved.id);
    if (index >= 0) S.displays[index] = saved;
    return true;
  }

  function showPage(page) {
    S.page = Math.min(Math.max(page, 0), pageCount() - 1);
    stage.showPage(S.page);
    renderPages();
  }

  $('#pages').addEventListener('click', async (event) => {
    const tab = event.target.closest('[data-page]');
    const action = event.target.closest('[data-pages]')?.dataset.pages;
    if (!tab && !action) return;
    if (!(await confirmLeave())) return;
    const count = pageCount();
    if (tab) {
      S.selected = null;
      showPage(Number(tab.dataset.page));
    } else if (action === 'add') {
      if (!(await setPageCount(count + 1))) return;
      S.selected = null;
      showPage(count);
    } else {
      // Der Server lehnt ab, solange auf der letzten Seite noch Widgets liegen.
      if (!(await setPageCount(count - 1))) return;
      S.selected = null;
      showPage(Math.min(S.page, count - 2));
    }
    renderPanel();
  });

  // ---------------------------------------------------------------- Panel

  function renderPanel() {
    setDirty(false);
    S.save = null;
    const widget = S.widgets.find((w) => w.id === S.selected);
    if (widget) renderWidgetPanel(widget);
    else if (S.display) renderDisplayPanel();
  }

  const field = (label, control, help = '') =>
    `<label class="field"><span>${esc(label)}</span>${control}${help ? `<small>${esc(help)}</small>` : ''}</label>`;

  const options = (pairs, current) =>
    pairs.map(([value, label]) => `<option value="${esc(value)}"${String(value) === String(current) ? ' selected' : ''}>${esc(label)}</option>`).join('');

  function renderDisplayPanel() {
    const d = S.display;
    const t = d.theme;
    const background = t.background.toLowerCase();
    const isCustom = !(background in BACKGROUNDS);
    const landscape = t.width >= t.height;
    const resolutionKey = `${Math.max(t.width, t.height)}x${Math.min(t.width, t.height)}`;
    const known = RESOLUTIONS.some(([w, h]) => `${w}x${h}` === resolutionKey);

    panel.innerHTML = `
      <h2>Display</h2>
      <p class="muted">Auflösung, Raster und Aussehen dieses Displays.</p>
      <form id="display-form" novalidate>
        ${field('Name', `<input name="name" value="${esc(d.name)}" maxlength="80" required>`)}
        ${field('Kurzname', `<input name="slug" value="${esc(d.slug)}" maxlength="40" pattern="[a-z0-9]+(-[a-z0-9]+)*" data-hint="Nur a–z, 0–9 und Bindestriche, z. B. flur." required>`, 'Teil der Adresse, z. B. flur. Nur a–z, 0–9 und Bindestriche.')}
        ${field(
          'Auflösung',
          `<select name="resolution">${options(
            [...RESOLUTIONS.map(([w, h, label]) => [`${w}x${h}`, label]), ['custom', 'Benutzerdefiniert']],
            known ? resolutionKey : 'custom',
          )}</select>`,
        )}
        <div class="cols">
          ${field('Breite (px)', `<input name="width" type="number" min="240" max="16384" value="${t.width}" required>`)}
          ${field('Höhe (px)', `<input name="height" type="number" min="240" max="16384" value="${t.height}" required>`)}
        </div>
        ${field(
          'Ausrichtung',
          `<select name="orientation">${options([['landscape', 'Querformat'], ['portrait', 'Hochformat']], landscape ? 'landscape' : 'portrait')}</select>`,
        )}
        ${field('Rasterzeilen', `<input name="grid_rows" type="number" min="2" max="48" value="${t.grid_rows}" required>`, `Das Raster hat immer ${d.grid_cols} Spalten.`)}
        ${field(
          'Seitenwechsel (Sekunden)',
          `<input name="page_interval" type="number" min="5" max="3600" value="${t.page_interval ?? 30}" required>`,
          'So lange bleibt eine Seite stehen. Gilt, sobald das Display mehrere Seiten hat; Seiten legt man über dem Raster an.',
        )}
        ${field(
          'Hintergrund',
          `<select name="background_preset">${options([...Object.entries(BACKGROUNDS), ['custom', 'Eigene Farbe']], isCustom ? 'custom' : background)}</select>`,
        )}
        <label class="field" id="custom-background"${isCustom ? '' : ' hidden'}>
          <span>Eigene Hintergrundfarbe</span>
          <input name="background" type="color" value="${esc(toColorInput(t.background))}">
        </label>
        <div class="cols">
          ${field('Textfarbe', `<input name="text_color" type="color" value="${esc(toColorInput(t.text_color))}">`)}
          ${field('Akzentfarbe', `<input name="accent" type="color" value="${esc(toColorInput(t.accent))}">`)}
        </div>
        ${field('Schrift', `<select name="font_family">${options(S.meta.fonts.map((f) => [f, FONT_LABELS[f] || f]), t.font_family)}</select>`)}
        <label class="field">
          <span>Schriftgröße: <output id="scale-out">${Math.round(t.scale * 100)}</output> %</span>
          <input name="scale" type="range" min="0.6" max="1.8" step="0.05" value="${t.scale}">
        </label>
        <fieldset class="layout">
          <legend>Hintergrundbild</legend>
          ${field(
            'Quelle',
            `<select name="bg_source">${options(
              [
                ['none', 'Kein Bild'],
                ['upload', 'Eigenes Foto'],
                ['bing', 'Bing – Bild des Tages'],
                ['wikimedia', 'Wikimedia Commons – Bild des Tages'],
                ['unsplash', 'Unsplash – Foto zum Suchbegriff'],
                ['flickr', 'Flickr – Foto zum Suchbegriff'],
                ['europeana', 'Europeana – Werk zum Suchbegriff'],
                ['feed', 'Bild-Feed – Bilder aus einem RSS- oder Atom-Feed'],
                ['chromecast', 'Chromecast-Hintergründe – Archiv von luke.lol'],
              ],
              t.bg_source || 'none',
            )}</select>`,
          )}
          <div id="bg-upload" data-live${t.bg_source === 'upload' ? '' : ' hidden'}>
            <div class="thumbs" id="bg-thumb"></div>
            <div class="inline">
              <button class="btn" type="button" id="bg-pick">Foto wählen</button>
              <input type="file" id="bg-file" accept="image/*" hidden>
            </div>
            <small>Das Foto wird sofort übernommen.</small>
          </div>
          <div id="bg-query-row" hidden>
            ${field(
              'Suchbegriff',
              `<input name="bg_query" value="${esc(t.bg_query || '')}" maxlength="80" placeholder="z. B. mountains, sea, forest">`,
              'Jeden Tag kommt ein anderes Bild zu diesem Begriff. Englische Begriffe finden meist mehr. Beim Speichern prüft Lumicore, ob die Quelle ein Bild liefert.',
            )}
          </div>
          <div id="bg-feed-row" hidden>
            ${field(
              'Adresse des Feeds',
              `<input name="bg_feed" type="url" value="${esc(t.bg_feed || '')}" maxlength="500" placeholder="https://example.org/feed.xml">`,
              'Jeden Tag kommt ein anderes Bild aus dem Feed. Beim Speichern prüft Lumicore, ob er Bilder enthält.',
            )}
          </div>
          <small id="bg-note"></small>
          <div id="bg-options"${(t.bg_source || 'none') === 'none' ? ' hidden' : ''}>
            <label class="field">
              <span>Abdunkeln: <output id="bg-dim-out">${Math.round((t.bg_dim ?? 0.45) * 100)}</output> %</span>
              <input name="bg_dim" type="range" min="0" max="0.9" step="0.05" value="${t.bg_dim ?? 0.45}">
            </label>
            <label class="check"><input type="checkbox" name="bg_credit"${t.bg_credit !== false ? ' checked' : ''}><span>Bildnachweis einblenden</span></label>
          </div>
        </fieldset>
        <fieldset class="layout">
          <legend>Nachtmodus</legend>
          ${field(
            'Nachts',
            `<select name="night_mode">${options([['off', 'Nichts ändern'], ['dim', 'Abdunkeln'], ['black', 'Schwarzes Bild']], t.night_mode)}</select>`,
          )}
          <div id="night-times"${t.night_mode === 'off' ? ' hidden' : ''}>
            <div class="cols">
              ${field('Von', `<input name="night_start" type="time" value="${esc(t.night_start)}" required>`)}
              ${field('Bis', `<input name="night_end" type="time" value="${esc(t.night_end)}" required>`)}
            </div>
            <label class="field" id="night-brightness"${t.night_mode === 'dim' ? '' : ' hidden'}>
              <span>Helligkeit nachts: <output id="night-out">${Math.round(t.night_brightness * 100)}</output> %</span>
              <input name="night_brightness" type="range" min="0.05" max="1" step="0.05" value="${t.night_brightness}">
            </label>
            <small>Die Zeiten gelten in der globalen Zeitzone. Ein schwarzes Bild schaltet nur OLED-Pixel wirklich aus; bei LCDs bleibt die Hintergrundbeleuchtung an.</small>
          </div>
          <label class="check"><input type="checkbox" name="pixel_shift"${t.pixel_shift ? ' checked' : ''}><span>Einbrennschutz (OLED): Inhalt jede Minute um wenige Pixel versetzen</span></label>
        </fieldset>
        <p class="dirty-note" id="dirty-note" hidden>Ungespeicherte Änderungen</p>
        <div class="actions">
          <button class="btn primary" type="submit">Speichern</button>
          <button class="btn" type="button" id="reload-display">Display neu laden</button>
          <button class="btn danger" type="button" id="delete-display">Löschen</button>
        </div>
      </form>
      <div class="kiosk">Adresse für den Kiosk-Browser<code>${esc(`${S.meta.base_url}/display/${d.slug}`)}</code></div>`;

    const form = $('#display-form');
    const el = form.elements;

    const applyResolution = () => {
      if (el.resolution.value === 'custom') return;
      const [long, short] = el.resolution.value.split('x').map(Number);
      const portrait = el.orientation.value === 'portrait';
      el.width.value = portrait ? short : long;
      el.height.value = portrait ? long : short;
    };
    el.resolution.addEventListener('change', applyResolution);
    el.orientation.addEventListener('change', () => {
      if (el.resolution.value !== 'custom') return applyResolution();
      const width = Number(el.width.value);
      const height = Number(el.height.value);
      const portrait = el.orientation.value === 'portrait';
      if (portrait !== height > width) {
        el.width.value = height;
        el.height.value = width;
      }
    });
    el.background_preset.addEventListener('change', () => {
      $('#custom-background').hidden = el.background_preset.value !== 'custom';
    });
    el.scale.addEventListener('input', () => {
      $('#scale-out').textContent = Math.round(el.scale.value * 100);
    });
    const BG_NOTES = {
      bing: 'Lumicore lädt täglich das Startseitenbild von Bing. Die Bilder sind urheberrechtlich geschützt; Microsoft erlaubt sie als Hintergrund zum privaten Gebrauch.',
      wikimedia: 'Lumicore lädt täglich das Bild des Tages von Wikimedia Commons. Die Bilder sind frei lizenziert; der Bildnachweis sollte eingeblendet bleiben.',
      unsplash: 'Braucht einen Access Key von Unsplash, einzutragen unter „Einstellungen“. Das Display lädt das Bild direkt von Unsplash, wie es dessen Richtlinien verlangen. Diese Richtlinien sehen die API nicht für automatische Hintergrundbild-Anwendungen vor; die Nutzung liegt in deiner Verantwortung.',
      flickr: 'Braucht einen API-Schlüssel von Flickr, einzutragen unter „Einstellungen“. Lumicore sucht nur unter frei lizenzierten Fotos; der Bildnachweis sollte eingeblendet bleiben. Dieses Produkt nutzt die Flickr-API, ist aber nicht von SmugMug, Inc. unterstützt oder zertifiziert.',
      europeana: 'Braucht einen API-Schlüssel von Europeana, einzutragen unter „Einstellungen“. Lumicore sucht nur unter frei verwendbaren Werken aus europäischen Museen und Archiven; der Bildnachweis sollte eingeblendet bleiben.',
      chromecast: 'Lumicore lädt täglich ein Bild aus dem Archiv der Chromecast-Hintergrundbilder auf luke.lol. Die Fotos sind urheberrechtlich geschützt und nicht frei lizenziert; gedacht ist das nur für den privaten Gebrauch, die Nutzung liegt in deiner Verantwortung. Der Bildnachweis sollte eingeblendet bleiben.',
      feed: 'Der Server liest den Feed und lädt die Bilder, das Display spricht nicht mit der Quelle. Ob die Bilder verwendet werden dürfen, hängt vom Feed ab und liegt in deiner Verantwortung; der Bildnachweis sollte eingeblendet bleiben.',
    };
    const SEARCH_SOURCES = ['unsplash', 'flickr', 'europeana'];
    const syncBackground = () => {
      const source = el.bg_source.value;
      $('#bg-upload').hidden = source !== 'upload';
      $('#bg-options').hidden = source === 'none';
      $('#bg-query-row').hidden = !SEARCH_SOURCES.includes(source);
      $('#bg-feed-row').hidden = source !== 'feed';
      $('#bg-note').textContent = BG_NOTES[source] || '';
      const name = S.display.theme.bg_image;
      $('#bg-thumb').innerHTML = name ? `<div class="thumb"><img src="/media/${esc(name)}" alt="Aktuelles Hintergrundbild"></div>` : '';
    };
    syncBackground();
    el.bg_source.addEventListener('change', syncBackground);
    el.bg_dim.addEventListener('input', () => {
      $('#bg-dim-out').textContent = Math.round(el.bg_dim.value * 100);
    });
    $('#bg-pick').addEventListener('click', () => $('#bg-file').click());
    $('#bg-file').addEventListener('change', async () => {
      const file = $('#bg-file').files[0];
      $('#bg-file').value = '';
      if (!file) return;
      $('#bg-pick').disabled = true;
      const saved = await attempt(async () => api('POST', `/displays/${d.id}/background`, await shrinkPhoto(file, 3840)), 'Hintergrundbild übernommen');
      $('#bg-pick').disabled = false;
      if (!saved) return;
      // Nur das Bild übernehmen; ungespeicherte Eingaben im Formular bleiben stehen.
      S.display = { ...S.display, theme: { ...S.display.theme, bg_source: 'upload', bg_image: saved.theme.bg_image } };
      const index = S.displays.findIndex((other) => other.id === saved.id);
      if (index >= 0) S.displays[index] = S.display;
      syncBackground();
    });
    el.night_mode.addEventListener('change', () => {
      $('#night-times').hidden = el.night_mode.value === 'off';
      $('#night-brightness').hidden = el.night_mode.value !== 'dim';
    });
    el.night_brightness.addEventListener('input', () => {
      $('#night-out').textContent = Math.round(el.night_brightness.value * 100);
    });

    S.save = async () => {
      if (!validate(form)) return false;
      const theme = {
        // Vom aktuellen Stand ausgehen: die Seitenzahl ändert sich außerhalb dieses Formulars.
        ...S.display.theme,
        page_interval: Number(el.page_interval.value),
        width: Number(el.width.value),
        height: Number(el.height.value),
        grid_rows: Number(el.grid_rows.value),
        background: el.background_preset.value === 'custom' ? el.background.value : el.background_preset.value,
        text_color: el.text_color.value,
        accent: el.accent.value,
        font_family: el.font_family.value,
        scale: Number(el.scale.value),
        bg_source: el.bg_source.value,
        bg_query: el.bg_query.value.trim(),
        bg_feed: el.bg_feed.value.trim(),
        bg_dim: Number(el.bg_dim.value),
        bg_credit: el.bg_credit.checked,
        night_mode: el.night_mode.value,
        night_start: el.night_start.value,
        night_end: el.night_end.value,
        night_brightness: Number(el.night_brightness.value),
        pixel_shift: el.pixel_shift.checked,
      };
      const saved = await attempt(
        () => api('PUT', `/displays/${d.id}`, { name: el.name.value, slug: el.slug.value, theme }),
        'Display gespeichert',
      );
      if (!saved) return false;
      setDirty(false);
      const slugChanged = saved.slug !== d.slug;
      await loadDisplays();
      if (slugChanged) {
        selectDisplay(saved.id);
      } else {
        S.display = saved;
        renderTabs();
        renderPanel();
      }
      return true;
    };
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      S.save();
    });

    $('#reload-display').addEventListener('click', () =>
      attempt(() => api('POST', `/displays/${d.id}/reload`), 'Display lädt neu'),
    );
    $('#delete-display').addEventListener('click', async () => {
      if (!(await ask(tr('Display „{0}“ mit allen Widgets löschen?', d.name), 'Löschen'))) return;
      const done = await attempt(async () => {
        await api('DELETE', `/displays/${d.id}`);
        return true;
      }, 'Display gelöscht');
      if (!done) return;
      await loadDisplays();
      selectDisplay(S.displays[0]?.id);
    });
  }

  /** Farbfelder des Browsers verstehen nur #rrggbb. */
  function toColorInput(color) {
    const hex = String(color || '').replace('#', '');
    if (hex.length === 3) return `#${[...hex].map((c) => c + c).join('')}`.toLowerCase();
    if (hex.length >= 6) return `#${hex.slice(0, 6)}`.toLowerCase();
    return '#000000';
  }

  // ------------------------------------------------- Widget-Einstellungen

  function schemaField(key, spec, value) {
    const name = `cfg.${key}`;
    const current = value ?? spec.default ?? '';
    const help = spec.description || '';

    if (spec.type === 'boolean') {
      return `<label class="check"><input type="checkbox" name="${name}"${current ? ' checked' : ''}><span>${esc(spec.title)}</span></label>`;
    }
    if (spec.enum) {
      const labels = spec['x-enum-labels'] || spec.enum;
      return field(spec.title, `<select name="${name}">${options(spec.enum.map((v, i) => [v, labels[i]]), current)}</select>`, help);
    }
    if (spec.type === 'integer' || spec.type === 'number') {
      const min = spec.minimum !== undefined ? ` min="${spec.minimum}"` : '';
      const max = spec.maximum !== undefined ? ` max="${spec.maximum}"` : '';
      const step = spec.type === 'integer' ? '1' : 'any';
      return field(spec.title, `<input type="number" name="${name}" value="${esc(current)}" step="${step}"${min}${max}>`, help);
    }
    switch (spec['x-widget']) {
      case 'calendars':
      case 'tasklists':
      case 'entities': {
        // Die Auswahl steckt als JSON in einem versteckten Feld und wird mit dem Formular gespeichert.
        const picker = {
          calendars: { key: 'calendar', noun: 'Kalender', kinds: 'caldav,microsoft' },
          tasklists: { key: 'list', noun: 'Liste', kinds: 'caldav,microsoft' },
          entities: { key: 'entity', noun: 'Entität', kinds: 'homeassistant' },
        }[spec['x-widget']];
        return `<div class="field source-picker" data-name="${name}" data-endpoint="${spec['x-widget']}"
              data-key="${picker.key}" data-noun="${picker.noun}" data-kinds="${picker.kinds}">
            <span>${esc(spec.title)}</span>
            <input type="hidden" name="${name}" value="${esc(JSON.stringify(Array.isArray(current) ? current : []))}">
            <ul class="picked"></ul>
            <select data-live aria-label="${picker.noun} aus einem Konto hinzufügen"></select>
            <input type="search" class="picker-filter" data-live placeholder="Filtern …" aria-label="Auswahl filtern" hidden>
            <div class="results"></div>
            ${help ? `<small>${esc(help)}</small>` : ''}
          </div>`;
      }
      case 'photos':
        // Fotos werden sofort übernommen (data-live) und zählen nicht als ungespeicherte Änderung.
        return `<div class="field" data-live>
            <span>${esc(spec.title)}</span>
            <div class="thumbs" id="photo-thumbs"></div>
            <div class="inline">
              <button class="btn" type="button" id="photo-add">Fotos hinzufügen</button>
              <input type="file" id="photo-files" accept="image/*" multiple hidden>
            </div>
            <small id="photo-state" aria-live="polite" data-help="${esc(help)}"></small>
          </div>`;
      case 'textarea':
        return field(spec.title, `<textarea name="${name}" rows="4" spellcheck="false">${esc(current)}</textarea>`, help);
      case 'color':
        return field(spec.title, `<input type="color" name="${name}" value="${esc(toColorInput(current))}">`, help);
      case 'timezone':
        return field(spec.title, `<input name="${name}" value="${esc(current)}" list="timezones" autocomplete="off">`, help);
      case 'geocode':
        return `<div class="field">
            <span>${esc(spec.title)}</span>
            <div class="inline">
              <input name="${name}" value="${esc(current)}" autocomplete="off" data-geocode>
              <button class="btn" type="button" id="geocode-search">Suchen</button>
            </div>
            <div class="results" id="geocode-results"></div>
            ${help ? `<small>${esc(help)}</small>` : ''}
          </div>`;
      default:
        return field(spec.title, `<input name="${name}" value="${esc(current)}" autocomplete="off">`, help);
    }
  }

  const PHOTO_MAX_EDGE = 2560;

  /**
   * Verkleinert ein Foto vor dem Upload auf höchstens 2560 px Kantenlänge. Handyfotos
   * sind sonst unnötig groß für ein Wanddisplay. Kann der Browser die Datei nicht
   * lesen, geht sie unverändert hinaus und der Server entscheidet.
   */
  async function shrinkPhoto(file, maxEdge = PHOTO_MAX_EDGE) {
    if (file.type === 'image/gif') return file;
    try {
      const bitmap = await createImageBitmap(file);
      const scale = Math.min(1, maxEdge / Math.max(bitmap.width, bitmap.height));
      if (scale === 1 && file.size <= 1.5 * 1024 * 1024) {
        bitmap.close();
        return file;
      }
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      const context = canvas.getContext('2d');
      // JPEG kennt keine Transparenz: durchsichtige Bereiche werden schwarz wie das Display.
      context.fillStyle = '#000';
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      bitmap.close();
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/jpeg', 0.86));
      return blob || file;
    } catch {
      return file;
    }
  }

  /** Verdrahtet Fotoliste, Upload und Löschen im Formular eines Foto-Widgets. */
  function bindPhotos(widgetId) {
    const thumbs = $('#photo-thumbs');
    if (!thumbs) return;
    const state = $('#photo-state');
    const files = $('#photo-files');
    const add = $('#photo-add');

    const draw = () => {
      const names = S.widgets.find((w) => w.id === widgetId)?.config?.photos || [];
      thumbs.innerHTML = names
        .map(
          (name, i) => `<div class="thumb">
              <img src="/media/${esc(name)}" alt="Foto ${i + 1}" loading="lazy">
              <button type="button" data-remove="${esc(name)}" aria-label="Foto ${i + 1} entfernen">×</button>
            </div>`,
        )
        .join('');
      const count = names.length === 1 ? '1 Foto' : `${names.length} Fotos`;
      state.textContent = names.length ? `${count}. ${state.dataset.help}` : `Noch keine Fotos. ${state.dataset.help}`;
    };
    const store = (saved) => {
      const index = S.widgets.findIndex((w) => w.id === widgetId);
      // Nur die Fotoliste übernehmen; ungespeicherte Eingaben im Formular bleiben unberührt.
      if (index >= 0) S.widgets[index].config = { ...S.widgets[index].config, photos: saved.config.photos };
    };

    add.addEventListener('click', () => files.click());
    files.addEventListener('change', async () => {
      const chosen = [...files.files];
      files.value = '';
      if (!chosen.length) return;
      add.disabled = true;
      let done = 0;
      for (const file of chosen) {
        state.textContent = `Foto ${done + 1} von ${chosen.length} wird hochgeladen …`;
        const blob = await shrinkPhoto(file);
        const saved = await attempt(() => api('POST', `/widgets/${widgetId}/photos`, blob));
        if (!saved) break;
        store(saved);
        done++;
      }
      add.disabled = false;
      if (!$('#photo-thumbs')) return; // Das Formular wurde inzwischen geschlossen.
      draw();
      // Nach einem Fehler bleibt dessen Meldung stehen; die Zahl der Fotos steht unter der Liste.
      if (done === chosen.length) toast(done === 1 ? 'Foto hinzugefügt' : `${done} Fotos hinzugefügt`);
    });

    thumbs.addEventListener('click', async (event) => {
      const button = event.target.closest('[data-remove]');
      if (!button) return;
      button.disabled = true;
      const saved = await attempt(() => api('DELETE', `/widgets/${widgetId}/photos/${button.dataset.remove}`));
      if (saved) store(saved);
      draw();
    });

    draw();
  }

  /** Liest eine als JSON in einem versteckten Feld abgelegte Liste. */
  function readList(input) {
    try {
      const list = JSON.parse(input.value);
      return Array.isArray(list) ? list : [];
    } catch {
      return [];
    }
  }

  /** Verdrahtet die Auswahl von Kalendern oder Aufgabenlisten aus verbundenen Konten. */
  function bindSources(form) {
    for (const picker of form.querySelectorAll('.source-picker')) bindSourcePicker(form, picker);
  }

  function bindSourcePicker(form, picker) {
    const { name, endpoint, key, noun } = picker.dataset;
    const kinds = picker.dataset.kinds.split(',');
    // Nur Konten anbieten, die zu diesem Feld passen (z. B. Home Assistant für Entitäten).
    const accounts = S.accounts.filter((a) => kinds.includes(a.kind));
    const input = form.elements[name];
    const list = $('.picked', picker);
    const select = $('select', picker);
    const filter = $('.picker-filter', picker);
    const results = $('.results', picker);
    const accountName = (id) => S.accounts.find((a) => a.id === id)?.name || tr('entferntes Konto');

    const draw = () => {
      list.innerHTML = readList(input)
        .map(
          (s, i) => `<li>
              <span translate="no">${esc(s.name || tr(noun))}<small>${esc(accountName(s.account))}</small></span>
              <button type="button" data-index="${i}" aria-label="${esc(s.name || noun)} entfernen">×</button>
            </li>`,
        )
        .join('');
    };
    const write = (sources) => {
      input.value = JSON.stringify(sources);
      draw();
      setDirty(true);
    };

    select.innerHTML =
      `<option value="">${accounts.length ? `${noun} aus Konto hinzufügen …` : 'Noch kein passendes Konto verbunden'}</option>` +
      accounts.map((a) => `<option value="${esc(a.id)}">${esc(a.name)}</option>`).join('');
    select.disabled = !accounts.length;

    select.addEventListener('change', async () => {
      const account = select.value;
      results.innerHTML = '';
      filter.hidden = true;
      filter.value = '';
      if (!account) return;
      results.innerHTML = '<div class="none">Wird geladen …</div>';
      const calendars = await attempt(() => api('GET', `/accounts/${account}/${endpoint}`));
      if (select.value !== account) return;
      if (!calendars) return (results.innerHTML = '');
      // Lange Listen (Home Assistant hat schnell Hunderte Entitäten) bekommen ein Filterfeld.
      filter.hidden = calendars.length <= 12;
      const offer = () => {
        const picked = readList(input);
        const words = filter.value.trim().toLowerCase();
        const open = calendars
          .map((c, i) => [c, i])
          .filter(([c]) => !picked.some((s) => s.account === account && s[key] === c.id))
          .filter(([c]) => !words || `${c.name} ${c.detail || ''}`.toLowerCase().includes(words));
        const more = open.length - 50;
        results.innerHTML = open.length
          ? open
              .slice(0, 50)
              .map(([c, i]) => `<button type="button" data-index="${i}">${esc(c.name)}${c.detail ? ` <span class="region">${esc(c.detail)}</span>` : ''}</button>`)
              .join('') + (more > 0 ? `<div class="none">${more} weitere. Bitte filtern.</div>` : '')
          : `<div class="none">${words ? 'Kein Treffer.' : calendars.length ? 'Aus diesem Konto ist bereits alles ausgewählt.' : `Dieses Konto bietet hier nichts an (${noun}).`}</div>`;
      };
      filter.oninput = offer;
      results.onclick = (event) => {
        const button = event.target.closest('[data-index]');
        if (!button) return;
        const chosen = calendars[Number(button.dataset.index)];
        write([...readList(input), { account, [key]: chosen.id, name: chosen.name }]);
        offer();
      };
      offer();
    });

    list.addEventListener('click', (event) => {
      const button = event.target.closest('[data-index]');
      if (!button) return;
      write(readList(input).filter((_, i) => i !== Number(button.dataset.index)));
      // Ein entfernter Kalender soll in der offenen Auswahl wieder auftauchen.
      if (select.value) select.dispatchEvent(new Event('change'));
    });

    draw();
  }

  function readConfig(form, schema) {
    const config = {};
    for (const [key, spec] of Object.entries(schema.properties)) {
      const input = form.elements[`cfg.${key}`];
      if (!input) continue;
      if (spec.type === 'boolean') config[key] = input.checked;
      else if (spec.type === 'integer' || spec.type === 'number') config[key] = input.value === '' ? null : Number(input.value);
      else if (spec.type === 'array') config[key] = readList(input);
      else config[key] = input.value;
    }
    return config;
  }

  function renderStatus() {
    const el = $('#widget-status');
    const widget = S.widgets.find((w) => w.id === S.selected);
    if (!el || !widget) return;
    const status = widget.status || {};
    const time = status.updated_at
      ? new Date(status.updated_at).toLocaleString(LOCALE, { dateStyle: 'short', timeStyle: 'medium' })
      : null;
    el.classList.toggle('is-error', !!status.last_error);
    if (status.last_error) {
      el.textContent = tr('Fehler: {0}', translate(status.last_error)) + (time ? tr(' (letzter gültiger Stand: {0})', time) : '');
    } else {
      el.textContent = time ? tr('Zuletzt aktualisiert: {0}', time) : tr('Noch keine Daten abgerufen');
    }
  }

  function renderWidgetPanel(widget) {
    const kind = kindOf(widget.widget_type);
    const schema = kind.schema;
    const order = schema['x-order'] || Object.keys(schema.properties);
    const fields = order.map((key) => schemaField(key, schema.properties[key], widget.config?.[key])).join('');

    panel.innerHTML = `
      <button class="link" type="button" id="back">← Display-Einstellungen</button>
      <h2>${esc(kind.name)}</h2>
      <p class="muted">${esc(kind.description)}</p>
      <form id="widget-form" novalidate>
        ${field('Titel', `<input name="title" value="${esc(widget.title)}" maxlength="80" placeholder="Ohne Titel">`)}
        ${fields}
        ${
          kind.polls
            ? field(
                'Aktualisierung (Sekunden)',
                `<input name="refresh" type="number" min="${kind.min_refresh}" max="604800" value="${widget.refresh_interval_sec}" required>`,
                `Mindestens ${kind.min_refresh} Sekunden.`,
              )
            : ''
        }
        <label class="check"><input type="checkbox" name="enabled"${widget.enabled ? ' checked' : ''}><span>Auf dem Display anzeigen</span></label>
        <fieldset class="layout" data-live>
          <legend>Position und Größe</legend>
          <div class="cols4">
            ${field('Spalte', '<input name="lay.x" type="number" min="1" step="1" inputmode="numeric">')}
            ${field('Zeile', '<input name="lay.y" type="number" min="1" step="1" inputmode="numeric">')}
            ${field('Breite', '<input name="lay.w" type="number" min="1" step="1" inputmode="numeric">')}
            ${field('Höhe', '<input name="lay.h" type="number" min="1" step="1" inputmode="numeric">')}
          </div>
          ${
            pageCount() > 1
              ? field(
                  'Seite',
                  `<select name="lay.page">${options(
                    Array.from({ length: pageCount() }, (_, i) => [String(i), `Seite ${i + 1}`]),
                    String(widget.page || 0),
                  )}</select>`,
                )
              : ''
          }
          <small>Wird sofort übernommen.</small>
        </fieldset>
        ${kind.polls ? '<div class="status" id="widget-status"></div>' : ''}
        <p class="dirty-note" id="dirty-note" hidden>Ungespeicherte Änderungen</p>
        <div class="actions">
          <button class="btn primary" type="submit">Speichern</button>
          ${kind.polls ? '<button class="btn" type="button" id="refresh-widget">Jetzt aktualisieren</button>' : ''}
          <button class="btn danger" type="button" id="delete-widget">Löschen</button>
        </div>
      </form>`;
    renderStatus();

    const form = $('#widget-form');
    $('#back').addEventListener('click', () => select(null));
    syncLayoutFields();

    form.querySelector('.layout').addEventListener('change', async (event) => {
      if (event.target.name === 'lay.page') {
        // Auf eine andere Seite verschieben; der Editor wechselt mit.
        const select = event.target;
        const moved = await attempt(() => api('PUT', `/widgets/${widget.id}`, { page: Number(select.value) }), 'Widget verschoben');
        if (moved) S.page = moved.page;
        else select.value = String(widget.page || 0);
        return;
      }
      const read = (name) => Math.round(Number(form.elements[name].value));
      const wanted = { grid_x: read('lay.x') - 1, grid_y: read('lay.y') - 1, grid_w: read('lay.w'), grid_h: read('lay.h') };
      queueLayout(widget.id, (current) => {
        const valid = LAYOUT_KEYS.every((key) => Number.isFinite(wanted[key])) && fits(current, wanted);
        if (valid && !collides(widget.id, wanted)) return wanted;
        toast(valid ? 'Dort liegt bereits ein Widget' : 'Das passt nicht in das Raster', true);
        return null;
      });
      // Abgelehnte Eingaben zurücksetzen, sobald die Änderung verarbeitet ist.
      S.queue.then(() => syncLayoutFields(true));
    });

    S.save = async () => {
      if (!validate(form)) return false;
      const body = {
        title: form.elements.title.value,
        config: readConfig(form, schema),
        enabled: form.elements.enabled.checked,
      };
      if (kind.polls) body.refresh_interval_sec = Number(form.elements.refresh.value);
      const saved = await attempt(() => api('PUT', `/widgets/${widget.id}`, body), 'Widget gespeichert');
      if (!saved) return false;
      const index = S.widgets.findIndex((w) => w.id === widget.id);
      if (index >= 0) S.widgets[index] = saved;
      renderPanel();
      return true;
    };
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      S.save();
    });

    $('#refresh-widget')?.addEventListener('click', async (event) => {
      event.target.disabled = true;
      const status = await attempt(() => api('POST', `/widgets/${widget.id}/refresh`));
      event.target.disabled = false;
      if (!status) return;
      const current = S.widgets.find((w) => w.id === widget.id);
      if (current) current.status = status;
      renderStatus();
    });

    $('#delete-widget').addEventListener('click', async () => {
      if (!(await ask(tr('Dieses Widget löschen?'), 'Löschen'))) return;
      const done = await attempt(async () => {
        await api('DELETE', `/widgets/${widget.id}`);
        return true;
      }, 'Widget gelöscht');
      if (!done) return;
      setDirty(false);
      select(null);
    });

    bindPhotos(widget.id);
    bindSources(form);

    // Ortssuche des Wetter-Widgets
    const geoInput = form.querySelector('[data-geocode]');
    if (geoInput) {
      const results = $('#geocode-results');
      const search = async () => {
        const query = geoInput.value.trim();
        if (query.length < 2) return;
        results.innerHTML = '<div class="none">Suche …</div>';
        const places = await attempt(() => api('GET', `/geocode?q=${encodeURIComponent(query)}&lang=${window.I18N.lang}`));
        if (!places) return (results.innerHTML = '');
        if (!places.length) return (results.innerHTML = '<div class="none">Kein Ort gefunden</div>');
        results.innerHTML = places
          .map((p, i) => `<button type="button" data-index="${i}">${esc(p.name)} <span class="region">${esc(p.region)}</span></button>`)
          .join('');
        results.onclick = (event) => {
          const button = event.target.closest('[data-index]');
          if (!button) return;
          const chosen = places[Number(button.dataset.index)];
          geoInput.value = chosen.name;
          form.elements['cfg.latitude'].value = chosen.latitude;
          form.elements['cfg.longitude'].value = chosen.longitude;
          results.innerHTML = '';
          setDirty(true);
        };
      };
      $('#geocode-search').addEventListener('click', search);
      geoInput.addEventListener('keydown', (event) => {
        if (event.key !== 'Enter') return;
        event.preventDefault();
        search();
      });
    }
  }

  // -------------------------------------------------------- Einstellungen

  const dialog = $('#settings-dialog');
  const IMAGE_KEYS = ['unsplash_key', 'flickr_key', 'europeana_key'];

  /** Abmelden gibt es nur, wenn die Verwaltung ein Passwort hat. */
  function showLogout() {
    $('#logout').hidden = !S.settings.has_password;
  }

  $('#logout').addEventListener('click', async () => {
    if (!(await confirmLeave())) return;
    await fetch('/api/logout', { method: 'POST' }).catch(() => {});
    // Ohne Sitzung zeigt der Server unter derselben Adresse die Anmeldeseite.
    location.reload();
  });
  const settingsForm = $('#settings-form');

  $('#open-settings').addEventListener('click', () => {
    const el = settingsForm.elements;
    el.timezone.value = S.settings.timezone;
    el.units.value = S.settings.units;
    el.language.value = S.settings.language || 'auto';
    for (const name of IMAGE_KEYS) el[name].value = S.settings[name] || '';
    el.admin_password.value = '';
    el.remove_password.checked = false;
    $('#remove-password-row').hidden = !S.settings.has_password;
    $('#password-state').textContent = S.settings.has_password
      ? 'Die Verwaltung ist passwortgeschützt. Ein neues Passwort ersetzt das bisherige.'
      : 'Ohne Passwort kann jeder im Netzwerk die Verwaltung öffnen. Der Benutzername ist beliebig.';
    dialog.showModal();
  });

  $('#settings-cancel').addEventListener('click', () => dialog.close());

  settingsForm.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (!validate(settingsForm)) return;
    const el = settingsForm.elements;
    const body = { timezone: el.timezone.value.trim(), units: el.units.value, language: el.language.value };
    for (const name of IMAGE_KEYS) body[name] = el[name].value.trim();
    if (el.remove_password.checked) body.admin_password = '';
    else if (el.admin_password.value) body.admin_password = el.admin_password.value;
    const saved = await attempt(() => api('PUT', '/settings', body), 'Einstellungen gespeichert');
    if (!saved) return;
    S.settings = saved;
    showLogout();
    dialog.close();
    // Lädt die Verwaltung neu, wenn eine andere Sprache gewählt wurde.
    window.I18N.sync(saved.language);
  });

  // --------------------------------------------------------------- Konten

  const accountsDialog = $('#accounts-dialog');
  const caldavForm = $('#caldav-form');
  const msForm = $('#ms-form');
  const KIND_LABELS = { caldav: 'CalDAV', microsoft: 'Microsoft', homeassistant: 'Home Assistant' };
  /** Kennung der laufenden Microsoft-Anmeldung; ein neuer Wert beendet das alte Nachfragen. */
  let msAttempt = 0;

  async function loadAccounts() {
    const accounts = await attempt(() => api('GET', '/accounts'));
    if (accounts) S.accounts = accounts;
  }

  function renderAccounts() {
    $('#account-list').innerHTML = S.accounts.length
      ? S.accounts
          .map(
            (a) => `<li>
                <span><strong translate="no">${esc(a.name)}</strong><small>${esc(KIND_LABELS[a.kind] || a.kind)} · ${esc(a.detail)}</small></span>
                <button class="btn danger" type="button" data-remove="${esc(a.id)}" aria-label="Konto ${esc(a.name)} entfernen">Entfernen</button>
              </li>`,
          )
          .join('')
      : '<li class="none">Noch kein Konto verbunden.</li>';
  }

  /** Nach einer Änderung an den Konten: Liste neu zeichnen und ein offenes Kalender-Formular auffrischen. */
  async function accountsChanged() {
    await loadAccounts();
    renderAccounts();
    if (!S.dirty && $('.source-picker')) renderPanel();
  }

  function applyCaldavPreset() {
    const icloud = caldavForm.elements.preset.value === 'icloud';
    $('#caldav-url-row').hidden = icloud;
    caldavForm.elements.url.required = !icloud;
    $('#caldav-user-help').textContent = icloud ? 'Die E-Mail-Adresse der Apple-ID.' : '';
    $('#caldav-pass-help').textContent = icloud
      ? 'Ein app-spezifisches Passwort, nicht das Passwort der Apple-ID. Es lässt sich unter account.apple.com bei „Anmeldung und Sicherheit“ erzeugen.'
      : 'Wenn der Server App-Passwörter anbietet, am besten ein eigenes für Lumicore anlegen.';
  }
  caldavForm.elements.preset.addEventListener('change', applyCaldavPreset);

  $('#open-accounts').addEventListener('click', async () => {
    const tenant = msForm.elements.tenant;
    const stored = S.settings.ms_tenant || 'common';
    // Eine eigene Verzeichnis-ID steht nicht in der Auswahl und wird ergänzt.
    if (![...tenant.options].some((o) => o.value === stored)) tenant.add(new Option(`Verzeichnis ${stored}`, stored));
    tenant.value = stored;
    msForm.elements.client_id.value = S.settings.ms_client_id || '';
    applyCaldavPreset();
    renderAccounts();
    accountsDialog.showModal();
    await accountsChanged();
  });

  $('#accounts-close').addEventListener('click', () => accountsDialog.close());
  accountsDialog.addEventListener('close', () => {
    msAttempt++;
    $('#ms-code').hidden = true;
  });

  $('#account-list').addEventListener('click', async (event) => {
    const button = event.target.closest('[data-remove]');
    if (!button) return;
    const account = S.accounts.find((a) => a.id === button.dataset.remove);
    if (!(await ask(tr('Konto „{0}“ entfernen? Seine Kalender verschwinden aus allen Widgets.', account?.name), 'Entfernen'))) return;
    const done = await attempt(async () => {
      await api('DELETE', `/accounts/${button.dataset.remove}`);
      return true;
    }, 'Konto entfernt');
    if (done) await accountsChanged();
  });

  caldavForm.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (!validate(caldavForm)) return;
    const el = caldavForm.elements;
    const submit = caldavForm.querySelector('[type="submit"]');
    submit.disabled = true;
    const result = await attempt(() =>
      api('POST', '/accounts/caldav', {
        name: el.name.value,
        url: el.preset.value === 'icloud' ? 'https://caldav.icloud.com' : el.url.value.trim(),
        username: el.username.value.trim(),
        password: el.password.value,
      }),
    );
    submit.disabled = false;
    if (!result) return;
    const n = result.calendars.length;
    toast(`Konto verbunden, ${n === 1 ? '1 Kalender' : `${n} Kalender`} gefunden`);
    caldavForm.reset();
    applyCaldavPreset();
    $('#caldav-fold').open = false;
    await accountsChanged();
  });

  const haForm = $('#ha-form');
  haForm.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (!validate(haForm)) return;
    const el = haForm.elements;
    const submit = haForm.querySelector('[type="submit"]');
    submit.disabled = true;
    const result = await attempt(
      () => api('POST', '/accounts/homeassistant', { name: el.name.value, url: el.url.value.trim(), token: el.token.value.trim() }),
      'Home Assistant verbunden',
    );
    submit.disabled = false;
    if (!result) return;
    haForm.reset();
    $('#ha-fold').open = false;
    await accountsChanged();
  });

  msForm.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (!validate(msForm)) return;
    const el = msForm.elements;
    const box = $('#ms-code');
    const submit = msForm.querySelector('[type="submit"]');
    const attemptId = ++msAttempt;
    submit.disabled = true;
    const started = await attempt(() =>
      api('POST', '/accounts/microsoft/start', { client_id: el.client_id.value.trim(), tenant: el.tenant.value }),
    );
    submit.disabled = false;
    if (!started || attemptId !== msAttempt) return;
    S.settings.ms_client_id = el.client_id.value.trim();
    S.settings.ms_tenant = el.tenant.value;

    box.hidden = false;
    box.innerHTML = `
      <p>Öffne am Telefon oder Rechner diese Seite und gib den Code ein:</p>
      <p><a href="${esc(started.verification_uri)}" target="_blank" rel="noopener">${esc(started.verification_uri)}</a></p>
      <p class="code">${esc(started.user_code)}</p>
      <p class="muted">Lumicore wartet auf die Bestätigung. Der Code gilt ${Math.round(started.expires_in / 60)} Minuten.</p>`;

    // Im vorgegebenen Takt nachfragen, bis bestätigt, abgelehnt oder der Dialog geschlossen ist.
    while (attemptId === msAttempt) {
      await new Promise((resolve) => setTimeout(resolve, started.interval * 1000));
      if (attemptId !== msAttempt) return;
      const result = await attempt(() => api('POST', '/accounts/microsoft/poll', { pending: started.pending }));
      if (attemptId !== msAttempt) return;
      if (!result) {
        box.hidden = true;
        return;
      }
      if (result.status === 'done') {
        box.hidden = true;
        $('#ms-fold').open = false;
        toast(`Konto verbunden: ${result.account.name}`);
        await accountsChanged();
        return;
      }
    }
  });

  // ------------------------------------------------------------ Sicherung

  const importDialog = $('#import-dialog');
  const importFile = $('#import-file');
  /** Die gewählte, vom Server geprüfte, aber noch nicht eingespielte Sicherungsdatei. */
  let importBackup = null;

  $('#import-pick').addEventListener('click', () => importFile.click());

  importFile.addEventListener('change', async () => {
    const file = importFile.files[0];
    // Zurücksetzen, damit dieselbe Datei erneut gewählt werden kann.
    importFile.value = '';
    if (!file) return;
    // Der Server prüft die Datei und meldet ihren Inhalt, ohne schon etwas zu ändern.
    const info = await attempt(() => api('POST', '/import?preview=true', file));
    if (!info) return;
    importBackup = file;
    const count = (n, one, many) => (n === 1 ? tr(one) : tr(many, n));
    const date = new Date(info.exported_at);
    const when = Number.isNaN(date.getTime())
      ? ''
      : tr(' vom {0}', date.toLocaleString(LOCALE, { dateStyle: 'medium', timeStyle: 'short' }));
    $('#import-summary').textContent =
      tr(
        'Die Sicherung{0} enthält {1}, {2} und {3}. ',
        when,
        count(info.displays, '1 Display', '{0} Displays'),
        count(info.widgets, '1 Widget', '{0} Widgets'),
        count(info.photos, '1 Foto', '{0} Fotos'),
      ) + tr('Sie ersetzt alle vorhandenen Displays, Widgets und Einstellungen. Das Admin-Passwort bleibt, wie es ist.');
    importDialog.showModal();
  });

  importDialog.addEventListener('click', async (event) => {
    const choice = event.target.closest('[data-choice]')?.dataset.choice;
    if (!choice) return;
    if (choice === 'cancel') return importDialog.close();
    const done = await attempt(() => api('POST', '/import', importBackup));
    if (!done) return;
    // Alle IDs sind neu vergeben: die Verwaltung von Grund auf neu laden.
    setDirty(false);
    history.replaceState(null, '', location.pathname);
    location.reload();
  });

  // ------------------------------------------------------ Ersteinrichtung

  const setupDialog = $('#setup-dialog');
  const setupForm = $('#setup-form');
  /** Der in der Ortssuche gewählte Treffer; `null`, solange keiner gewählt ist. */
  let setupPlace = null;

  function showSetupPlace() {
    $('#setup-place-state').textContent = setupPlace
      ? `Gewählt: ${[setupPlace.name, setupPlace.region].filter(Boolean).join(', ')}`
      : 'Leer lassen, wenn kein Wetter gewünscht ist.';
  }

  function openSetup() {
    const el = setupForm.elements;
    const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    el.timezone.value = S.settings.timezone || browserZone || 'UTC';
    el.units.value = S.settings.units;
    setupPlace = null;
    showSetupPlace();
    setupDialog.showModal();
  }

  async function searchSetupPlace() {
    const input = setupForm.elements.place;
    const results = $('#setup-results');
    const query = input.value.trim();
    if (query.length < 2) return;
    results.innerHTML = '<div class="none">Suche …</div>';
    const places = await attempt(() => api('GET', `/geocode?q=${encodeURIComponent(query)}&lang=${window.I18N.lang}`));
    if (!places) return (results.innerHTML = '');
    if (!places.length) return (results.innerHTML = '<div class="none">Kein Ort gefunden</div>');
    results.innerHTML = places
      .map((p, i) => `<button type="button" data-index="${i}">${esc(p.name)} <span class="region">${esc(p.region)}</span></button>`)
      .join('');
    results.onclick = (event) => {
      const button = event.target.closest('[data-index]');
      if (!button) return;
      setupPlace = places[Number(button.dataset.index)];
      input.value = setupPlace.name;
      if (setupPlace.timezone) setupForm.elements.timezone.value = setupPlace.timezone;
      results.innerHTML = '';
      showSetupPlace();
    };
  }

  $('#setup-search').addEventListener('click', searchSetupPlace);
  setupForm.elements.place.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter') return;
    event.preventDefault();
    searchSetupPlace();
  });
  setupForm.elements.place.addEventListener('input', () => {
    // Ein geänderter Text passt nicht mehr zum gewählten Treffer.
    if (setupPlace && setupForm.elements.place.value.trim() !== setupPlace.name) {
      setupPlace = null;
      showSetupPlace();
    }
  });

  async function finishSetup(body, success) {
    const done = await attempt(() => api('POST', '/setup', body), success);
    if (!done) return;
    S.settings = done.settings;
    setupDialog.close();
  }

  $('#setup-skip').addEventListener('click', () => finishSetup({ skip: true }));

  setupForm.addEventListener('submit', (event) => {
    event.preventDefault();
    if (!validate(setupForm)) return;
    const el = setupForm.elements;
    if (el.place.value.trim() && !setupPlace) {
      toast('Bitte den Ort suchen und einen Treffer wählen, oder das Feld leeren.', true);
      el.place.focus();
      return;
    }
    finishSetup(
      {
        display_id: S.display.id,
        timezone: el.timezone.value.trim(),
        units: el.units.value,
        place: setupPlace && { name: setupPlace.name, latitude: setupPlace.latitude, longitude: setupPlace.longitude },
        calendar_urls: el.calendar.value.trim(),
      },
      'Lumicore ist eingerichtet',
    );
  });

  // ---------------------------------------------------------------- Start

  async function init() {
    try {
      [S.meta, S.settings] = await Promise.all([api('GET', '/meta'), api('GET', '/settings')]);
      // Lädt die Seite neu, wenn der Server eine andere Sprache vorgibt als zuletzt gemerkt.
      window.I18N.sync(S.settings.language);
      showLogout();
      await loadDisplays();
      S.accounts = await api('GET', '/accounts');
    } catch (error) {
      panel.innerHTML = `<h2>Verwaltung nicht erreichbar</h2><p class="muted">${esc(error.message)}</p>`;
      return;
    }
    const zones = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [];
    $('#timezones').innerHTML = ['UTC', ...zones].map((zone) => `<option value="${esc(zone)}">`).join('');
    renderPalette();
    const wanted = S.displays.find((d) => d.slug === decodeURIComponent(location.hash.slice(1)));
    selectDisplay((wanted || S.displays[0])?.id);
    if (!S.settings.setup_done && S.display) openSetup();
  }

  init();
})();
