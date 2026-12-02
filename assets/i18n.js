// Lumicore – Sprachen der Oberfläche.
//
// Die Texte im Code sind deutsch und dienen zugleich als Schlüssel. Eine weitere Sprache
// ist eine Tabelle „deutscher Text → Übersetzung“ in DICTS. Platzhalter heißen {0}, {1} …
//
// Zwei Wege führen zur Übersetzung:
//  - `I18N.t('Text {0}', wert)` an Stellen, die Text zusammensetzen (Display, Meldungen).
//  - In der Verwaltung übersetzt ein MutationObserver jeden Textknoten und die Attribute
//    title, placeholder, aria-label und alt. So erscheinen auch die Texte des Servers
//    (Formularfelder, Widget-Namen) in der gewählten Sprache. Bereiche mit
//    `translate="no"` (Inhalte der Nutzer, die Vorschau) bleiben unberührt.
//
// Fehlt ein Eintrag, bleibt der deutsche Text stehen.
(() => {
  'use strict';

  const EN = {
    // ------------------------------------------------------------ Display
    'Keine Verbindung zum Server': 'No connection to the server',
    'Gefühlt {0}°': 'Feels like {0}°',
    Heute: 'Today',
    Morgen: 'Tomorrow',
    Jetzt: 'Now',
    'Heute · bis {0}': 'Today · until {0}',
    'Heute · ganztägig': 'Today · all day',
    'Morgen · ganztägig': 'Tomorrow · all day',
    '{0} · ganztägig': '{0} · all day',
    'Jetzt · bis {0}': 'Now · until {0}',
    'In {0} Min. · {1}': 'In {0} min · {1}',
    'In {0} Std. · {1}': 'In {0} h · {1}',
    'Heute · {0}': 'Today · {0}',
    'Morgen · {0}': 'Tomorrow · {0}',
    'Keine anstehenden Termine': 'No upcoming events',
    'Seit {0} fällig': 'Overdue since {0}',
    'Seit gestern fällig': 'Overdue since yesterday',
    'Alles erledigt': 'All done',
    'und {0} weitere': 'and {0} more',
    'Unbekannter Widget-Typ „{0}“': 'Unknown widget type “{0}”',
    'Noch keine Fotos': 'No photos yet',
    'Noch keine Adresse': 'No address yet',
    'Dieses Display ist noch leer': 'This display is still empty',
    'Daten werden geladen …': 'Loading data …',
    'Code scannen oder im Browser öffnen, um das Display einzurichten': 'Scan the code or open the address in a browser to set up this display',
    'Das Display „{0}“ gibt es nicht': 'There is no display “{0}”',

    // Home Assistant
    An: 'On',
    Aus: 'Off',
    Zuhause: 'Home',
    Unterwegs: 'Away',
    Offen: 'Open',
    Geschlossen: 'Closed',
    Öffnet: 'Opening',
    Schließt: 'Closing',
    Verriegelt: 'Locked',
    Entriegelt: 'Unlocked',
    Läuft: 'Playing',
    Pausiert: 'Paused',
    Bereit: 'Idle',
    Heizen: 'Heating',
    Kühlen: 'Cooling',
    Automatik: 'Auto',
    Lädt: 'Charging',
    Reinigt: 'Cleaning',
    Angedockt: 'Docked',
    'Scharf (zu Hause)': 'Armed (home)',
    'Scharf (abwesend)': 'Armed (away)',
    Unscharf: 'Disarmed',
    Alarm: 'Alarm',
    Bewegung: 'Motion',
    Ruhig: 'Clear',
    Belegt: 'Occupied',
    Frei: 'Vacant',
    Anwesend: 'Present',
    Abwesend: 'Absent',
    Nass: 'Wet',
    Trocken: 'Dry',
    Rauch: 'Smoke',
    'Kein Rauch': 'No smoke',
    Gas: 'Gas',
    'Kein Gas': 'No gas',
    Problem: 'Problem',
    'In Ordnung': 'OK',
    Schwach: 'Low',
    Verbunden: 'Connected',
    Getrennt: 'Disconnected',
    Hell: 'Bright',
    Dunkel: 'Dark',
    'Update verfügbar': 'Update available',
    Aktuell: 'Up to date',

    // Wetter
    Klar: 'Clear',
    'Überwiegend klar': 'Mostly clear',
    'Leicht bewölkt': 'Partly cloudy',
    Bedeckt: 'Overcast',
    Nebel: 'Fog',
    Reifnebel: 'Freezing fog',
    'Leichter Nieselregen': 'Light drizzle',
    Nieselregen: 'Drizzle',
    'Starker Nieselregen': 'Heavy drizzle',
    'Gefrierender Nieselregen': 'Freezing drizzle',
    'Leichter Regen': 'Light rain',
    Regen: 'Rain',
    'Starker Regen': 'Heavy rain',
    'Gefrierender Regen': 'Freezing rain',
    'Leichter Schneefall': 'Light snow',
    Schneefall: 'Snow',
    'Starker Schneefall': 'Heavy snow',
    Schneegriesel: 'Snow grains',
    'Leichte Regenschauer': 'Light showers',
    Regenschauer: 'Showers',
    'Heftige Regenschauer': 'Heavy showers',
    Schneeschauer: 'Snow showers',
    Gewitter: 'Thunderstorm',
    'Gewitter mit Hagel': 'Thunderstorm with hail',
    Unbekannt: 'Unknown',

    // --------------------------------------------------------- Verwaltung
    'Lumicore – Verwaltung': 'Lumicore – Admin',
    'Display öffnen': 'Open display',
    Konten: 'Accounts',
    Einstellungen: 'Settings',
    'Widget hinzufügen': 'Add widget',
    'Seiten des Displays': 'Pages of the display',
    'Widgets ziehen, um sie zu verschieben. Die Ecke unten rechts ändert die Größe. Antippen öffnet die Einstellungen. Mit der Tastatur: Tab wählt ein Widget, Pfeiltasten verschieben es, Umschalt + Pfeiltasten ändern die Größe, Enter öffnet die Einstellungen.':
      'Drag widgets to move them. The bottom right corner resizes. A tap opens the settings. With the keyboard: Tab selects a widget, arrow keys move it, Shift + arrow keys resize it, Enter opens the settings.',
    Zeitzone: 'Time zone',
    'Gilt für Uhren ohne eigene Zeitzone und für ganztägige Termine.': 'Applies to clocks without a time zone of their own and to all-day events.',
    'Einheiten für neue Wetter-Widgets': 'Units for new weather widgets',
    'Metrisch (°C, km/h)': 'Metric (°C, km/h)',
    'Imperial (°F, mph)': 'Imperial (°F, mph)',
    Sprache: 'Language',
    'Automatisch (Sprache des Browsers)': 'Automatic (browser language)',
    'Gilt für die Verwaltung und alle Displays.': 'Applies to the admin interface and all displays.',
    'Admin-Passwort': 'Admin password',
    'Unverändert lassen': 'Leave unchanged',
    'Passwortschutz entfernen': 'Remove password protection',
    Sicherung: 'Backup',
    'Enthält alle Displays, Widgets, Fotos, Konten und Einstellungen samt Kalender-Adressen, Passwörtern und Token, aber nicht das Admin-Passwort. Die Datei gehört deshalb an einen sicheren Ort.':
      'Contains all displays, widgets, photos, accounts and settings including calendar addresses, passwords and tokens, but not the admin password. Keep the file in a safe place.',
    Exportieren: 'Export',
    'Importieren …': 'Import …',
    Speichern: 'Save',
    Abbrechen: 'Cancel',
    'Änderungen speichern?': 'Save changes?',
    'Du hast Einstellungen geändert, aber noch nicht gespeichert.': 'You have changed settings but not saved them yet.',
    Verwerfen: 'Discard',
    'Ein Konto wird einmal verbunden. Danach wählen die Widgets daraus ihre Kalender, Listen oder Entitäten.':
      'An account is connected once. Widgets then pick their calendars, lists or entities from it.',
    'iCloud oder anderen CalDAV-Server verbinden': 'Connect iCloud or another CalDAV server',
    Anbieter: 'Provider',
    'Anderer Server (Nextcloud, Fastmail …)': 'Other server (Nextcloud, Fastmail …)',
    'Server-Adresse': 'Server address',
    Benutzername: 'User name',
    Passwort: 'Password',
    'Name (optional)': 'Name (optional)',
    'z. B. Familie': 'e.g. Family',
    Verbinden: 'Connect',
    'Microsoft 365 oder Outlook verbinden': 'Connect Microsoft 365 or Outlook',
    'Anwendungs-ID': 'Application ID',
    'Die ID einer eigenen App-Registrierung bei Microsoft Entra. Dort muss „Öffentliche Clientflows zulassen“ aktiviert sein, und die App braucht die delegierten Berechtigungen Calendars.Read, Tasks.Read und User.Read. Die README beschreibt die Schritte.':
      'The ID of your own app registration in Microsoft Entra. “Allow public client flows” must be enabled there, and the app needs the delegated permissions Calendars.Read, Tasks.Read and User.Read. The README describes the steps.',
    Kontotyp: 'Account type',
    'Privat-, Firmen- und Schulkonten': 'Personal, work and school accounts',
    'Nur private Konten (Outlook.com)': 'Personal accounts only (Outlook.com)',
    'Nur Firmen- und Schulkonten': 'Work and school accounts only',
    'Code anfordern': 'Request code',
    'Home Assistant verbinden': 'Connect Home Assistant',
    Adresse: 'Address',
    Zugriffstoken: 'Access token',
    'Ein langlebiges Zugriffstoken. Es lässt sich in Home Assistant im eigenen Profil unter „Sicherheit“ erstellen.':
      'A long-lived access token. Create one in Home Assistant in your profile under “Security”.',
    'z. B. Zuhause': 'e.g. Home',
    Schließen: 'Close',
    'Sicherung einspielen?': 'Restore backup?',
    'Alles ersetzen': 'Replace everything',
    'Willkommen bei Lumicore': 'Welcome to Lumicore',
    'Drei Angaben, dann steht ein erstes Layout mit Uhr, Wetter und Kalender. Alles lässt sich später ändern.':
      'Three details and you have a first layout with clock, weather and calendar. Everything can be changed later.',
    'Ort für das Wetter': 'Place for the weather',
    'z. B. Wien': 'e.g. Vienna',
    Suchen: 'Search',
    'Leer lassen, wenn kein Wetter gewünscht ist.': 'Leave empty if you do not want weather.',
    'Wird beim Wählen eines Ortes übernommen.': 'Filled in when you pick a place.',
    Einheiten: 'Units',
    'Kalender-Adresse (optional)': 'Calendar address (optional)',
    'Die geheime iCal-Adresse aus Google, iCloud, Nextcloud oder Exchange. Weitere Kalender lassen sich später ergänzen.':
      'The secret iCal address from Google, iCloud, Nextcloud or Exchange. More calendars can be added later.',
    Überspringen: 'Skip',
    Einrichten: 'Set up',

    // admin.js
    'Anfrage fehlgeschlagen (HTTP {0})': 'Request failed (HTTP {0})',
    'Display angelegt': 'Display created',
    '{0}: Spalte {1}, Zeile {2}, {3} breit, {4} hoch': '{0}: column {1}, row {2}, {3} wide, {4} high',
    ', ausgeblendet': ', hidden',
    'Dort liegt bereits ein Widget': 'There is already a widget there',
    'Das passt nicht in das Raster': 'That does not fit the grid',
    'Größe ändern': 'Resize',
    '+ {0}': '+ {0}',
    'Seite {0}': 'Page {0}',
    '+ Seite': '+ Page',
    'Letzte Seite entfernen': 'Remove last page',
    'Auflösung, Raster und Aussehen dieses Displays.': 'Resolution, grid and appearance of this display.',
    Name: 'Name',
    Kurzname: 'Short name',
    'Teil der Adresse, z. B. flur. Nur a–z, 0–9 und Bindestriche.': 'Part of the address, e.g. hallway. Only a–z, 0–9 and hyphens.',
    Auflösung: 'Resolution',
    Benutzerdefiniert: 'Custom',
    '7-Zoll-Panel · 1024 × 600': '7-inch panel · 1024 × 600',
    'Breite (px)': 'Width (px)',
    'Höhe (px)': 'Height (px)',
    Ausrichtung: 'Orientation',
    Querformat: 'Landscape',
    Hochformat: 'Portrait',
    Rasterzeilen: 'Grid rows',
    'Das Raster hat immer {0} Spalten.': 'The grid always has {0} columns.',
    'Seitenwechsel (Sekunden)': 'Page change (seconds)',
    'So lange bleibt eine Seite stehen. Gilt, sobald das Display mehrere Seiten hat; Seiten legt man über dem Raster an.':
      'How long a page stays up. Applies once the display has several pages; pages are added above the grid.',
    Hintergrund: 'Background',
    'Mirror-Black (OLED, Spionspiegel)': 'Mirror black (OLED, two-way mirror)',
    'Slate (normales Display)': 'Slate (ordinary display)',
    'Eigene Farbe': 'Custom colour',
    'Eigene Hintergrundfarbe': 'Custom background colour',
    Textfarbe: 'Text colour',
    Akzentfarbe: 'Accent colour',
    Schrift: 'Font',
    'Inter (Standard)': 'Inter (default)',
    'Schriftgröße:': 'Font size:',
    Hintergrundbild: 'Background image',
    Quelle: 'Source',
    'Kein Bild': 'No image',
    'Eigenes Foto': 'Own photo',
    'Bing – Bild des Tages': 'Bing – image of the day',
    'Wikimedia Commons – Bild des Tages': 'Wikimedia Commons – picture of the day',
    'Foto wählen': 'Choose photo',
    'Das Foto wird sofort übernommen.': 'The photo is applied immediately.',
    'Abdunkeln:': 'Dim:',
    'Bildnachweis einblenden': 'Show image credit',
    Nachtmodus: 'Night mode',
    Nachts: 'At night',
    'Nichts ändern': 'Change nothing',
    Abdunkeln: 'Dim',
    'Schwarzes Bild': 'Black screen',
    Von: 'From',
    Bis: 'Until',
    'Helligkeit nachts:': 'Brightness at night:',
    'Die Zeiten gelten in der globalen Zeitzone. Ein schwarzes Bild schaltet nur OLED-Pixel wirklich aus; bei LCDs bleibt die Hintergrundbeleuchtung an.':
      'Times are in the global time zone. A black screen only switches OLED pixels off; on LCDs the backlight stays on.',
    'Einbrennschutz (OLED): Inhalt jede Minute um wenige Pixel versetzen': 'Burn-in protection (OLED): shift the content by a few pixels every minute',
    'Ungespeicherte Änderungen': 'Unsaved changes',
    'Display neu laden': 'Reload display',
    Löschen: 'Delete',
    'Adresse für den Kiosk-Browser': 'Address for the kiosk browser',
    'Lumicore lädt täglich das Startseitenbild von Bing. Die Bilder sind urheberrechtlich geschützt; Microsoft erlaubt sie als Hintergrund zum privaten Gebrauch.':
      'Lumicore fetches the Bing home page image every day. The images are copyrighted; Microsoft permits them as wallpaper for private use.',
    'Lumicore lädt täglich das Bild des Tages von Wikimedia Commons. Die Bilder sind frei lizenziert; der Bildnachweis sollte eingeblendet bleiben.':
      'Lumicore fetches the picture of the day from Wikimedia Commons every day. The images are freely licensed; the credit should stay visible.',
    'Aktuelles Hintergrundbild': 'Current background image',
    'Hintergrundbild übernommen': 'Background image applied',
    'Display gespeichert': 'Display saved',
    'Display lädt neu': 'Display is reloading',
    'Display „{0}“ mit allen Widgets löschen?': 'Delete display “{0}” with all its widgets?',
    'Display gelöscht': 'Display deleted',
    Kalender: 'Calendar',
    Liste: 'List',
    Entität: 'Entity',
    '{0} aus einem Konto hinzufügen': 'Add {0} from an account',
    '{0} aus Konto hinzufügen …': 'Add {0} from account …',
    'Noch kein passendes Konto verbunden': 'No matching account connected yet',
    'Filtern …': 'Filter …',
    'Auswahl filtern': 'Filter the selection',
    'Fotos hinzufügen': 'Add photos',
    'Foto {0}': 'Photo {0}',
    'Foto {0} entfernen': 'Remove photo {0}',
    '1 Foto. {0}': '1 photo. {0}',
    '{0} Fotos. {1}': '{0} photos. {1}',
    'Noch keine Fotos. {0}': 'No photos yet. {0}',
    'Foto {0} von {1} wird hochgeladen …': 'Uploading photo {0} of {1} …',
    'Foto hinzugefügt': 'Photo added',
    '{0} Fotos hinzugefügt': '{0} photos added',
    'entferntes Konto': 'removed account',
    '{0} entfernen': 'Remove {0}',
    'Wird geladen …': 'Loading …',
    '{0} weitere. Bitte filtern.': '{0} more. Please filter.',
    'Kein Treffer.': 'No match.',
    'Aus diesem Konto ist bereits alles ausgewählt.': 'Everything from this account is already selected.',
    'Dieses Konto bietet hier nichts an ({0}).': 'This account offers nothing here ({0}).',
    'Fehler: {0}': 'Error: {0}',
    ' (letzter gültiger Stand: {0})': ' (last valid data: {0})',
    'Zuletzt aktualisiert: {0}': 'Last updated: {0}',
    'Noch keine Daten abgerufen': 'No data fetched yet',
    '← Display-Einstellungen': '← Display settings',
    Titel: 'Title',
    'Ohne Titel': 'No title',
    'Aktualisierung (Sekunden)': 'Refresh (seconds)',
    'Mindestens {0} Sekunden.': 'At least {0} seconds.',
    'Auf dem Display anzeigen': 'Show on the display',
    'Position und Größe': 'Position and size',
    Spalte: 'Column',
    Zeile: 'Row',
    Breite: 'Width',
    Höhe: 'Height',
    Seite: 'Page',
    'Wird sofort übernommen.': 'Applied immediately.',
    'Jetzt aktualisieren': 'Refresh now',
    'Widget verschoben': 'Widget moved',
    'Widget gespeichert': 'Widget saved',
    'Dieses Widget löschen?': 'Delete this widget?',
    'Widget gelöscht': 'Widget deleted',
    'Suche …': 'Searching …',
    'Kein Ort gefunden': 'No place found',
    'Die Verwaltung ist passwortgeschützt. Ein neues Passwort ersetzt das bisherige.': 'The admin interface is password protected. A new password replaces the current one.',
    'Ohne Passwort kann jeder im Netzwerk die Verwaltung öffnen. Der Benutzername ist beliebig.':
      'Without a password anyone on the network can open the admin interface. Any user name works.',
    'Einstellungen gespeichert': 'Settings saved',
    Entfernen: 'Remove',
    'Konto {0} entfernen': 'Remove account {0}',
    'Noch kein Konto verbunden.': 'No account connected yet.',
    'Die E-Mail-Adresse der Apple-ID.': 'The email address of the Apple ID.',
    'Ein app-spezifisches Passwort, nicht das Passwort der Apple-ID. Es lässt sich unter account.apple.com bei „Anmeldung und Sicherheit“ erzeugen.':
      'An app-specific password, not the Apple ID password. Create one at account.apple.com under “Sign-In and Security”.',
    'Wenn der Server App-Passwörter anbietet, am besten ein eigenes für Lumicore anlegen.': 'If the server offers app passwords, create a separate one for Lumicore.',
    'Verzeichnis {0}': 'Directory {0}',
    'Konto „{0}“ entfernen? Seine Kalender verschwinden aus allen Widgets.': 'Remove account “{0}”? Its calendars disappear from all widgets.',
    'Konto entfernt': 'Account removed',
    'Konto verbunden, 1 Kalender gefunden': 'Account connected, 1 calendar found',
    'Konto verbunden, {0} Kalender gefunden': 'Account connected, {0} calendars found',
    'Home Assistant verbunden': 'Home Assistant connected',
    'Öffne am Telefon oder Rechner diese Seite und gib den Code ein:': 'Open this page on your phone or computer and enter the code:',
    'Lumicore wartet auf die Bestätigung. Der Code gilt {0} Minuten.': 'Lumicore is waiting for the confirmation. The code is valid for {0} minutes.',
    'Konto verbunden: {0}': 'Account connected: {0}',
    ' vom {0}': ' from {0}',
    '1 Display': '1 display',
    '{0} Displays': '{0} displays',
    '1 Widget': '1 widget',
    '{0} Widgets': '{0} widgets',
    '1 Foto': '1 photo',
    '{0} Fotos': '{0} photos',
    'Die Sicherung{0} enthält {1}, {2} und {3}. ': 'The backup{0} contains {1}, {2} and {3}. ',
    'Sie ersetzt alle vorhandenen Displays, Widgets und Einstellungen. Das Admin-Passwort bleibt, wie es ist.':
      'It replaces all existing displays, widgets and settings. The admin password stays as it is.',
    'Gewählt: {0}': 'Selected: {0}',
    'Bitte den Ort suchen und einen Treffer wählen, oder das Feld leeren.': 'Please search for the place and pick a result, or clear the field.',
    'Lumicore ist eingerichtet': 'Lumicore is set up',
    'Verwaltung nicht erreichbar': 'Admin interface unavailable',

    // ------------------------------------------- Widget-Typen und Felder
    Uhr: 'Clock',
    'Uhrzeit und Datum, optional in einer anderen Zeitzone': 'Time and date, optionally in another time zone',
    Wetter: 'Weather',
    'Aktuelles Wetter und Vorhersage von Open-Meteo': 'Current weather and forecast from Open-Meteo',
    'Nächste Termine aus iCal-Kalendern': 'Upcoming events from iCal calendars and accounts',
    'Ein Wert aus einer beliebigen JSON-API, z. B. Home Assistant': 'A value from any JSON API, e.g. Home Assistant',
    'Zustände und Messwerte aus Home Assistant': 'States and readings from Home Assistant',
    Aufgaben: 'Tasks',
    'Aufgaben- oder Einkaufsliste aus Nextcloud, Microsoft To Do und anderen Konten': 'To-do or shopping list from Nextcloud, Microsoft To Do and other accounts',
    Fotos: 'Photos',
    'Diashow aus hochgeladenen Fotos': 'Slideshow of uploaded photos',
    Text: 'Text',
    'Freier Text, z. B. eine Notiz oder ein Zitat': 'Free text, e.g. a note or a quote',
    Webseite: 'Web page',
    'Bettet eine Webseite ein, z. B. ein Grafana-Panel oder eine Kamera': 'Embeds a web page, e.g. a Grafana panel or a camera',
    Design: 'Design',
    'Minimal Digital': 'Minimal digital',
    Analog: 'Analogue',
    Typografisch: 'Typographic',
    Zeitformat: 'Time format',
    '24 Stunden': '24 hours',
    '12 Stunden (AM/PM)': '12 hours (AM/PM)',
    'Dienstag, 1. Dezember': 'Tuesday, 1 December',
    'Di., 1. Dez. 2026': 'Tue, 1 Dec 2026',
    'Vorhersage (Tage)': 'Forecast (days)',
    'iCal-Adressen': 'iCal addresses',
    'Zeitraum (Tage)': 'Period (days)',
    'JSON-Pfad': 'JSON path',
    'Hervorheben, wenn': 'Highlight when',
    'Wechsel (Sekunden)': 'Change (seconds)',
    Textausrichtung: 'Text alignment',
    'Sekunden anzeigen': 'Show seconds',
    Datumsformat: 'Date format',
    'Kein Datum': 'No date',
    'IANA-Name, z. B. America/New_York. Leer = globale Zeitzone.': 'IANA name, e.g. America/New_York. Empty = global time zone.',
    Ort: 'Place',
    'Ort suchen und einen Treffer wählen; die Koordinaten werden übernommen.': 'Search for a place and pick a result; the coordinates are filled in.',
    Breitengrad: 'Latitude',
    Längengrad: 'Longitude',
    'Gefühlte Temperatur anzeigen': 'Show feels-like temperature',
    'Luftfeuchte und Wind anzeigen': 'Show humidity and wind',
    '0 blendet die Vorhersage aus.': '0 hides the forecast.',
    'Kalender aus Konten': 'Calendars from accounts',
    'Konten für iCloud, Nextcloud oder Microsoft 365 lassen sich oben unter „Konten“ verbinden.': 'Connect accounts for iCloud, Nextcloud or Microsoft 365 under “Accounts” at the top.',
    'Optional: eine .ics-Adresse pro Zeile, z. B. die geheime Adresse eines Google-Kalenders. Jeder Kalender bekommt eine eigene Farbe.':
      'Optional: one .ics address per line, e.g. the secret address of a Google calendar. Each calendar gets its own colour.',
    Darstellung: 'Layout',
    Terminliste: 'Agenda',
    Monatsübersicht: 'Month view',
    'Die Monatsübersicht braucht Platz, etwa 7 × 5 Rasterzellen. Anzahl, Zeitraum und Ort gelten nur für die Terminliste.':
      'The month view needs room, about 7 × 5 grid cells. Count, period and place only apply to the agenda.',
    'Anzahl Termine': 'Number of events',
    'Ort anzeigen': 'Show location',
    'Wird per GET vom Server abgerufen, z. B. http://homeassistant.local:8123/api/states/sensor.strom':
      'Fetched by the server with GET, e.g. http://homeassistant.local:8123/api/states/sensor.power',
    Header: 'Headers',
    'Ein Header pro Zeile, z. B. Authorization: Bearer …': 'One header per line, e.g. Authorization: Bearer …',
    'z. B. state oder data.sensors[0].temperature. Leer = gesamte Antwort.': 'e.g. state or data.sensors[0].temperature. Empty = whole response.',
    Beschriftung: 'Label',
    Einheit: 'Unit',
    Nachkommastellen: 'Decimal places',
    Schwellenwert: 'Threshold',
    'Optional. Der Wert wird hervorgehoben, sobald er die Schwelle über- oder unterschreitet.': 'Optional. The value is highlighted once it crosses the threshold.',
    'Wert über der Schwelle': 'Value above the threshold',
    'Wert unter der Schwelle': 'Value below the threshold',
    Hervorhebungsfarbe: 'Highlight colour',
    Entitäten: 'Entities',
    'Home Assistant wird oben unter „Konten“ verbunden. Angezeigt wird der Name aus Home Assistant.': 'Connect Home Assistant under “Accounts” at the top. The name from Home Assistant is shown.',
    Kacheln: 'Tiles',
    'Listen aus Konten': 'Lists from accounts',
    'Konten lassen sich oben unter „Konten“ verbinden. Gezeigt werden nur offene Aufgaben.': 'Connect accounts under “Accounts” at the top. Only open tasks are shown.',
    'Anzahl Einträge': 'Number of entries',
    'Fälligkeit anzeigen': 'Show due date',
    'Namen der Liste anzeigen': 'Show list name',
    'Fotos werden beim Hochladen verkleinert und sofort übernommen.': 'Photos are scaled down on upload and applied immediately.',
    Reihenfolge: 'Order',
    'Der Reihe nach': 'In order',
    Zufällig: 'Random',
    'Fläche füllen (beschneidet)': 'Fill the area (crops)',
    'Ganzes Foto zeigen': 'Show the whole photo',
    'Zeilenumbrüche bleiben erhalten.': 'Line breaks are kept.',
    Schriftgröße: 'Font size',
    Klein: 'Small',
    Mittel: 'Medium',
    Groß: 'Large',
    'Sehr groß': 'Very large',
    Linksbündig: 'Left',
    Zentriert: 'Centred',
    Rechtsbündig: 'Right',
    'Das Display lädt diese Seite direkt. Viele Seiten verbieten das Einbetten und bleiben dann leer.': 'The display loads this page directly. Many sites forbid embedding and then stay blank.',
    'Neu laden (Minuten)': 'Reload (minutes)',
    '0 lädt die Seite nur einmal.': '0 loads the page only once.',
    'Zoom (Prozent)': 'Zoom (percent)',

    // ------------------------------------- RSS / Atom, YouTube, Schrift je Widget
    'Meldungen aus einem RSS- oder Atom-Feed, z. B. Nachrichten': 'Headlines from an RSS or Atom feed, e.g. news',
    'Spielt ein Video, einen Livestream oder eine Playlist von YouTube': 'Plays a video, a live stream or a playlist from YouTube',
    'Feed-Adresse': 'Feed address',
    'RSS- oder Atom-Feed. Der Server ruft ihn ab, z. B. https://www.tagesschau.de/index~rss2.xml': 'RSS or Atom feed. The server fetches it, e.g. https://feeds.bbci.co.uk/news/rss.xml',
    'Eine Meldung im Wechsel': 'One headline at a time',
    'Anzahl Meldungen': 'Number of headlines',
    'Gilt nur für „Eine Meldung im Wechsel“.': 'Only applies to “One headline at a time”.',
    'Anrisstext anzeigen': 'Show summary',
    'Alter der Meldung anzeigen': 'Show age of the headline',
    'Namen des Feeds anzeigen': 'Show name of the feed',
    'Video oder Playlist': 'Video or playlist',
    'Adresse eines Videos, Livestreams oder einer Playlist bei YouTube. Das Display lädt das Video direkt von YouTube.': 'Address of a video, live stream or playlist on YouTube. The display loads the video directly from YouTube.',
    'Ohne Ton (nötig für den automatischen Start)': 'Muted (required for automatic start)',
    'Endlos wiederholen': 'Repeat endlessly',
    'Bedienelemente anzeigen': 'Show controls',
    'Wie das Display': 'Same as the display',
    'Keine Meldungen': 'No headlines',
    'Noch kein Video': 'No video yet',
    'Keine Adresse hinterlegt': 'No address set',
    'Die Adresse liefert keinen gültigen RSS- oder Atom-Feed': 'The address does not return a valid RSS or Atom feed',
    'Das ist keine Adresse eines YouTube-Videos oder einer Playlist': 'This is not the address of a YouTube video or playlist',

    'Bild-Feed – Bilder aus einem RSS- oder Atom-Feed': 'Image feed – pictures from an RSS or Atom feed',
    'Adresse des Feeds': 'Feed address',
    'Jeden Tag kommt ein anderes Bild aus dem Feed. Beim Speichern prüft Lumicore, ob er Bilder enthält.': 'Every day brings a different picture from the feed. When saving, Lumicore checks that it contains pictures.',
    'Der Server liest den Feed und lädt die Bilder, das Display spricht nicht mit der Quelle. Ob die Bilder verwendet werden dürfen, hängt vom Feed ab und liegt in deiner Verantwortung; der Bildnachweis sollte eingeblendet bleiben.': 'The server reads the feed and downloads the pictures; the display does not talk to the source. Whether the pictures may be used depends on the feed and is your responsibility; the credit should stay visible.',
    'Der Feed enthält keine Bilder': 'The feed contains no pictures',
    'Die Adresse des Bild-Feeds ist ungültig': 'The address of the image feed is invalid',
    'Die Adresse des Bild-Feeds muss mit http:// oder https:// beginnen': 'The address of the image feed must start with http:// or https://',
    'Für den Bild-Feed fehlt die Adresse': 'The image feed needs an address',
    'Bild-Feed': 'Image feed',

    'Chromecast-Hintergründe – Archiv von luke.lol': 'Chromecast backdrops – archive at luke.lol',
    'Lumicore lädt täglich ein Bild aus dem Archiv der Chromecast-Hintergrundbilder auf luke.lol. Die Fotos sind urheberrechtlich geschützt und nicht frei lizenziert; gedacht ist das nur für den privaten Gebrauch, die Nutzung liegt in deiner Verantwortung. Der Bildnachweis sollte eingeblendet bleiben.': 'Lumicore downloads a picture a day from the archive of Chromecast backdrop images at luke.lol. The photos are copyrighted and not freely licensed; this is meant for private use only and is your responsibility. The credit should stay visible.',
    'Chromecast-Archiv': 'Chromecast archive',

    // ----------------------------------------------- Meldungen des Servers
    'Das Konto wurde entfernt': 'The account has been removed',
    'Unbekannte Kontoart „{0}“': 'Unknown account type “{0}”',
    'Das Konto ist kein Home Assistant': 'The account is not a Home Assistant',
    'Verarbeitung der Aufgaben abgebrochen': 'Processing the tasks was aborted',
    'Kalender-Verarbeitung abgebrochen': 'Processing the calendar was aborted',
    'Es lassen sich höchstens {0} Konten verbinden': 'At most {0} accounts can be connected',
    'Die Server-Adresse muss mit https:// oder http:// beginnen': 'The server address must start with https:// or http://',
    'Benutzername und Passwort dürfen nicht leer sein': 'User name and password must not be empty',
    'Eine der Angaben ist zu lang': 'One of the values is too long',
    'Verbindung fehlgeschlagen: {0}': 'Connection failed: {0}',
    'Die Adresse muss mit http:// oder https:// beginnen': 'The address must start with http:// or https://',
    'Das Zugriffstoken fehlt oder eine Angabe ist zu lang': 'The access token is missing or a value is too long',
    'Entitäten konnten nicht geladen werden: {0}': 'Could not load entities: {0}',
    'Die Anwendungs-ID hat die Form 00000000-0000-0000-0000-000000000000': 'The application ID looks like 00000000-0000-0000-0000-000000000000',
    'Die Verzeichnis-Angabe ist ungültig': 'The directory is invalid',
    'Der Code ist abgelaufen. Bitte erneut verbinden.': 'The code has expired. Please connect again.',
    'Konto nicht gefunden': 'Account not found',
    'Kalender konnten nicht geladen werden: {0}': 'Could not load calendars: {0}',
    'Listen konnten nicht geladen werden: {0}': 'Could not load lists: {0}',
    'Die Sicherung enthält ein Konto mit ungültiger Kennung': 'The backup contains an account with an invalid ID',
    'Das Konto „{0}“ ist unvollständig': 'The account “{0}” is incomplete',
    'Anmeldung erforderlich': 'Sign-in required',
    'Passwort konnte nicht verarbeitet werden: {0}': 'Could not process the password: {0}',
    'Der Kurzname darf nur a–z, 0–9 und Bindestriche enthalten (höchstens 40 Zeichen)': 'The short name may only contain a–z, 0–9 and hyphens (at most 40 characters)',
    'Der Name muss 1 bis 80 Zeichen lang sein': 'The name must be 1 to 80 characters long',
    'Display nicht gefunden': 'Display not found',
    'Widget nicht gefunden': 'Widget not found',
    'Der Kurzname „{0}“ ist bereits vergeben': 'The short name “{0}” is already taken',
    'Auf den entfernten Seiten liegen noch Widgets. Bitte zuerst verschieben oder löschen.': 'There are still widgets on the removed pages. Please move or delete them first.',
    'Das letzte Display kann nicht gelöscht werden': 'The last display cannot be deleted',
    'Der Titel darf höchstens 80 Zeichen lang sein': 'The title may be at most 80 characters long',
    'Auf diesem Display ist kein Platz mehr frei': 'There is no room left on this display',
    'Unbekannter Widget-Typ': 'Unknown widget type',
    'Auf dieser Seite ist kein Platz mehr frei': 'There is no room left on this page',
    'Dieses Widget hat keine Datenquelle': 'This widget has no data source',
    'Ortssuche fehlgeschlagen: {0}': 'Place search failed: {0}',
    'Unbekannte Zeitzone „{0}“': 'Unknown time zone “{0}”',
    'Unbekanntes Einheitensystem': 'Unknown unit system',
    'Unbekannte Sprache': 'Unknown language',
    'Das Passwort muss mindestens 4 Zeichen lang sein': 'The password must be at least 4 characters long',
    'Der gewählte Ort ist unvollständig': 'The selected place is incomplete',
    'Die Quelle antwortet nicht mit JSON': 'The source does not answer with JSON',
    'Bing nennt kein Bild': 'Bing names no image',
    'Bing nennt eine unerwartete Bildadresse': 'Bing names an unexpected image address',
    'Wikimedia Commons nennt heute kein Bild': 'Wikimedia Commons names no image today',
    'Wikimedia Commons nennt keine Bildadresse': 'Wikimedia Commons names no image address',
    'Unbekannte Bildquelle „{0}“': 'Unknown image source “{0}”',
    'Die Quelle nennt keine Bildadresse': 'The source names no image address',
    'Die Quelle liefert kein unterstütztes Bildformat': 'The source delivers no supported image format',
    'Bild konnte nicht gespeichert werden': 'Could not save the image',
    'Kein unterstütztes Bildformat. Möglich sind JPEG, PNG, WebP, GIF und AVIF.': 'Unsupported image format. JPEG, PNG, WebP, GIF and AVIF are possible.',
    'Foto konnte nicht gespeichert werden: {0}': 'Could not save the photo: {0}',
    'Die Datei ist keine Lumicore-Sicherung': 'The file is not a Lumicore backup',
    'Die Sicherung hat Version {0}, diese Lumicore-Version liest nur Version {1}': 'The backup has version {0}, this Lumicore version only reads version {1}',
    'Die Sicherung enthält ein Konto doppelt': 'The backup contains an account twice',
    'Die Sicherung enthält kein Display': 'The backup contains no display',
    'Die Sicherung enthält mehr als {0} Displays': 'The backup contains more than {0} displays',
    'Der Kurzname „{0}“ kommt mehrfach vor': 'The short name “{0}” occurs more than once',
    'Display „{0}“: {1}': 'Display “{0}”: {1}',
    'Display „{0}“ hat mehr als {1} Widgets': 'Display “{0}” has more than {1} widgets',
    'Display „{0}“, {1}: {2}': 'Display “{0}”, {1}: {2}',
    'Die Sicherung ist beschädigt': 'The backup is damaged',
    'Die Sicherung enthält zu viele Fotos': 'The backup contains too many photos',
    'Zeitüberschreitung beim Abruf': 'Fetching timed out',
    'Anmeldung abgelehnt: Benutzername oder Passwort stimmen nicht': 'Sign-in rejected: wrong user name or password',
    'Die Server-Adresse ist ungültig': 'The server address is invalid',
    'Der Server verweist auf eine fremde Adresse': 'The server points to a foreign address',
    'Zeitüberschreitung bei der Verbindung': 'The connection timed out',
    'Server nicht erreichbar': 'Server unreachable',
    'Abruf fehlgeschlagen: {0}': 'Fetching failed: {0}',
    'Weiterleitung ohne Ziel': 'Redirect without a target',
    'Weiterleitung auf eine ungültige Adresse': 'Redirect to an invalid address',
    'Server antwortet mit HTTP {0}': 'Server answers with HTTP {0}',
    'Abruf abgebrochen: {0}': 'Fetching aborted: {0}',
    'Antwort ist größer als {0} MB': 'Response is larger than {0} MB',
    'Zu viele Weiterleitungen': 'Too many redirects',
    'Die Antwort des Servers ist kein gültiges XML': 'The server response is not valid XML',
    'Der Server nennt eine ungültige Adresse': 'The server names an invalid address',
    'Die Adresse des Kalenders ist ungültig': 'The calendar address is invalid',
    'Die Adresse der Liste ist ungültig': 'The list address is invalid',
    'Dieses Widget zeigt keine Fotos': 'This widget shows no photos',
    'Ein Widget fasst höchstens {0} Fotos': 'A widget holds at most {0} photos',
    'Foto nicht gefunden': 'Photo not found',
    '{0} muss ein Hex-Farbwert wie #000000 sein': '{0} must be a hex colour like #000000',
    'Unbekannte Schriftart': 'Unknown font',
    'Unbekannte Quelle für das Hintergrundbild': 'Unknown source for the background image',
    'Ungültiges Hintergrundbild': 'Invalid background image',
    'Ungültige Skalierung oder Helligkeit': 'Invalid scale or brightness',
    'Unbekannter Nachtmodus': 'Unknown night mode',
    'Beginn und Ende der Nacht müssen Uhrzeiten wie 22:00 sein': 'Start and end of the night must be times like 22:00',
    'Beginn und Ende der Nacht dürfen nicht gleich sein': 'Start and end of the night must differ',
    Hintergrundfarbe: 'Background colour',
    'Zeitüberschreitung bei der Verbindung zu Microsoft': 'The connection to Microsoft timed out',
    'Microsoft ist nicht erreichbar': 'Microsoft is unreachable',
    'Abruf bei Microsoft fehlgeschlagen: {0}': 'Fetching from Microsoft failed: {0}',
    'Die Anmeldung wurde abgelehnt': 'The sign-in was rejected',
    'Die Microsoft-Anmeldung ist abgelaufen. Bitte das Konto neu verbinden.': 'The Microsoft sign-in has expired. Please connect the account again.',
    'Microsoft lehnt die Anwendungs-ID ab. Ist „Öffentliche Clientflows zulassen“ aktiviert?': 'Microsoft rejects the application ID. Is “Allow public client flows” enabled?',
    'Microsoft meldet einen unbekannten Fehler': 'Microsoft reports an unknown error',
    'Microsoft meldet: {0}': 'Microsoft reports: {0}',
    'Microsoft antwortet mit unerwarteten Daten': 'Microsoft answers with unexpected data',
    'Microsoft lieferte kein Zugriffstoken': 'Microsoft delivered no access token',
    'Microsoft lieferte kein Refresh-Token': 'Microsoft delivered no refresh token',
    'Microsoft lieferte kein Feld „{0}“': 'Microsoft delivered no field “{0}”',
    'Microsoft Graph antwortet mit HTTP {0}': 'Microsoft Graph answers with HTTP {0}',
    'Die Graph-Adresse ist ungültig': 'The Graph address is invalid',
    'Kein Kalender ausgewählt': 'No calendar selected',
    'Ungültige iCal-Daten: {0}': 'Invalid iCal data: {0}',
    'Die Adresse liefert keine iCal-Daten': 'The address delivers no iCal data',
    'Die Adresse von Home Assistant ist ungültig': 'The Home Assistant address is invalid',
    'Home Assistant lehnt das Zugriffstoken ab': 'Home Assistant rejects the access token',
    'Home Assistant antwortet nicht mit JSON. Stimmt die Adresse?': 'Home Assistant does not answer with JSON. Is the address correct?',
    'Unter dieser Adresse antwortet kein Home Assistant': 'No Home Assistant answers at this address',
    'Keine Entität ausgewählt': 'No entity selected',
    'Keine Daten': 'No data',
    '„{0}“ enthält einen ungültigen Eintrag': '“{0}” contains an invalid entry',
    '„{0}“ fasst höchstens {1} Einträge': '“{0}” holds at most {1} entries',
    '„{0}“ muss eine Zahl sein': '“{0}” must be a number',
    '„{0}“ ist zu lang': '“{0}” is too long',
    'Ungültiger Wert für „{0}“': 'Invalid value for “{0}”',
    'Keine gültige Kalender-Adresse: {0}': 'Not a valid calendar address: {0}',
    'Die URL muss mit http:// oder https:// beginnen': 'The URL must start with http:// or https://',
    'Der Schwellenwert muss eine Zahl sein': 'The threshold must be a number',
    'Die Hervorhebungsfarbe muss ein Hex-Farbwert sein': 'The highlight colour must be a hex colour',
    'Der Widget-Typ „{0}“ hat keine Datenquelle': 'The widget type “{0}” has no data source',
    'Keine URL hinterlegt': 'No URL set',
    'Antwort ist kein gültiges JSON': 'The response is not valid JSON',
    'JSON-Pfad „{0}“ nicht gefunden': 'JSON path “{0}” not found',
    'Header ohne Doppelpunkt: {0}': 'Header without a colon: {0}',
    'Ungültiger Header-Name: {0}': 'Invalid header name: {0}',
    'Keine Liste ausgewählt': 'No list selected',
    'Breitengrad fehlt': 'Latitude is missing',
    'Längengrad fehlt': 'Longitude is missing',
    'Antwort von Open-Meteo ist kein gültiges JSON': 'The response from Open-Meteo is not valid JSON',
    'Open-Meteo lieferte keine aktuelle Temperatur': 'Open-Meteo delivered no current temperature',
    'Antwort der Ortssuche ist kein gültiges JSON': 'The response of the place search is not valid JSON',

    // Anmeldung, Formularprüfung, Bildquellen
    'Abmelden': 'Sign out',
    'Anmelden': 'Sign in',
    'Lumicore – Anmeldung': 'Lumicore – Sign in',
    'Lumicore – Einrichtung': 'Lumicore – Setup',
    'Für diesen Server ist noch kein Admin-Passwort festgelegt. Der Einrichtungscode steht im Protokoll des Servers: im Konsolenfenster oder unter „journalctl -u lumicore“.':
      'This server has no admin password yet. The setup code is in the server log: in the console window or under “journalctl -u lumicore”.',
    'Einrichtungscode': 'Setup code',
    'Neues Admin-Passwort': 'New admin password',
    'Passwort festlegen': 'Set password',
    'Zuerst ein Admin-Passwort festlegen': 'Set an admin password first',
    'Der Einrichtungscode stimmt nicht': 'The setup code is not correct',
    'Es ist bereits ein Admin-Passwort festgelegt': 'An admin password has already been set',
    'Anfragen von fremden Webseiten sind nicht erlaubt': 'Requests from other websites are not allowed',
    'Das Passwort stimmt nicht': 'The password is not correct',
    'Anmeldung fehlgeschlagen (HTTP {0})': 'Sign-in failed (HTTP {0})',
    'Der Server ist nicht erreichbar.': 'The server cannot be reached.',
    'Bitte dieses Feld ausfüllen.': 'Please fill in this field.',
    'Bitte eine Zahl eingeben.': 'Please enter a number.',
    'Bitte einen gültigen Wert eingeben.': 'Please enter a valid value.',
    'Bitte eine vollständige Adresse eingeben, z. B. https://example.org.': 'Please enter a full address, e.g. https://example.org.',
    'Der Wert muss mindestens {0} sein.': 'The value must be at least {0}.',
    'Der Wert darf höchstens {0} sein.': 'The value must be at most {0}.',
    'Bitte eine ganze Zahl eingeben.': 'Please enter a whole number.',
    'Nur a–z, 0–9 und Bindestriche, z. B. flur.': 'Only a–z, 0–9 and hyphens, e.g. hallway.',
    'Bildquellen': 'Image sources',
    'Für Hintergrundbilder von Unsplash, Flickr und Europeana verlangt der jeweilige Dienst einen eigenen API-Schlüssel. Die README beschreibt, woher man ihn bekommt.': 'For background images from Unsplash, Flickr and Europeana each service requires an API key of your own. The README describes where to get one.',
    'Flickr – API-Schlüssel': 'Flickr – API key',
    'Europeana – API-Schlüssel': 'Europeana – API key',
    'Enthält alle Displays, Widgets, Fotos, Konten und Einstellungen samt Kalender-Adressen, Passwörtern, Token und API-Schlüsseln, aber nicht das Admin-Passwort. Die Datei gehört deshalb an einen sicheren Ort.': 'Contains all displays, widgets, photos, accounts and settings including calendar addresses, passwords, tokens and API keys, but not the admin password. Keep the file in a safe place.',
    'Unsplash – Foto zum Suchbegriff': 'Unsplash – photo for a search term',
    'Flickr – Foto zum Suchbegriff': 'Flickr – photo for a search term',
    'Europeana – Werk zum Suchbegriff': 'Europeana – work for a search term',
    'Suchbegriff': 'Search term',
    'z. B. mountains, sea, forest': 'e.g. mountains, sea, forest',
    'Jeden Tag kommt ein anderes Bild zu diesem Begriff. Englische Begriffe finden meist mehr. Beim Speichern prüft Lumicore, ob die Quelle ein Bild liefert.': 'Every day a different image for this term is shown. English terms usually find more. When saving, Lumicore checks that the source delivers an image.',
    'Braucht einen Access Key von Unsplash, einzutragen unter „Einstellungen“. Das Display lädt das Bild direkt von Unsplash, wie es dessen Richtlinien verlangen. Diese Richtlinien sehen die API nicht für automatische Hintergrundbild-Anwendungen vor; die Nutzung liegt in deiner Verantwortung.': 'Needs an Unsplash access key, entered under “Settings”. The display loads the image directly from Unsplash, as its guidelines require. Those guidelines do not intend the API for automated wallpaper applications; using it is your responsibility.',
    'Braucht einen API-Schlüssel von Flickr, einzutragen unter „Einstellungen“. Lumicore sucht nur unter frei lizenzierten Fotos; der Bildnachweis sollte eingeblendet bleiben. Dieses Produkt nutzt die Flickr-API, ist aber nicht von SmugMug, Inc. unterstützt oder zertifiziert.': 'Needs a Flickr API key, entered under “Settings”. Lumicore only searches freely licensed photos; the credit should stay visible. This product uses the Flickr API but is not endorsed or certified by SmugMug, Inc.',
    'Braucht einen API-Schlüssel von Europeana, einzutragen unter „Einstellungen“. Lumicore sucht nur unter frei verwendbaren Werken aus europäischen Museen und Archiven; der Bildnachweis sollte eingeblendet bleiben.': 'Needs a Europeana API key, entered under “Settings”. Lumicore only searches freely reusable works from European museums and archives; the credit should stay visible.',
    'Für {0} fehlt der API-Schlüssel. Er wird unter „Einstellungen“ eingetragen.': 'The API key for {0} is missing. Enter it under “Settings”.',
    'Der API-Schlüssel enthält unerlaubte Zeichen oder ist zu lang': 'The API key contains invalid characters or is too long',
    'Unsplash findet zu diesem Suchbegriff kein Bild': 'Unsplash finds no image for this search term',
    'Flickr findet zu diesem Suchbegriff kein passendes Bild': 'Flickr finds no suitable image for this search term',
    'Europeana findet zu diesem Suchbegriff kein passendes Bild': 'Europeana finds no suitable image for this search term',
    '{0} lehnt den API-Schlüssel ab': '{0} rejects the API key',
    'Flickr meldet: {0}': 'Flickr reports: {0}',
    'Europeana meldet: {0}': 'Europeana reports: {0}',
    'Die Quelle nennt kein Bild': 'The source does not name an image',
  };

  const DICTS = { en: EN };
  const SUPPORTED = ['de', 'en'];
  const STORE_KEY = 'lumicore.lang';

  const browserLang = () => (String(navigator.language || 'de').toLowerCase().startsWith('de') ? 'de' : 'en');
  const readStored = () => {
    try {
      return localStorage.getItem(STORE_KEY);
    } catch {
      return null;
    }
  };

  const stored = readStored();
  const lang = SUPPORTED.includes(stored) ? stored : browserLang();
  const dict = DICTS[lang] || null;
  // Datums- und Zahlenformate folgen dem Browser, wenn er dieselbe Sprache spricht.
  const locale =
    lang === 'de'
      ? 'de-DE'
      : (navigator.languages || []).find((l) => l.toLowerCase().startsWith(lang)) || 'en-GB';

  const fill = (template, args) => template.replace(/\{(\d)\}/g, (_, i) => (args[i] === undefined ? '' : args[i]));

  /** Übersetzt einen festen Text; {0}, {1} … werden durch die weiteren Argumente ersetzt. */
  function t(text, ...args) {
    const template = dict && dict[text] !== undefined ? dict[text] : text;
    return args.length ? fill(template, args) : template;
  }

  // Schlüssel mit Platzhaltern als Muster, längste zuerst (die genaueren treffen zuerst).
  let patterns = null;
  const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  function buildPatterns() {
    patterns = Object.keys(dict)
      .filter((key) => /\{\d\}/.test(key))
      .sort((a, b) => b.length - a.length)
      .map((key) => {
        const order = [];
        const source = key
          .trim()
          .split(/\{(\d)\}/)
          .map((part, i) => (i % 2 ? (order.push(Number(part)), '(.+?)') : escapeRe(part)))
          .join('');
        return { re: new RegExp(`^${source}$`, 's'), order, out: dict[key].trim() };
      });
  }

  const cache = new Map();

  /**
   * Sucht die Übersetzung eines fertigen Textes; `null`, wenn es keine gibt.
   * `deep` gilt für Meldungen des Servers: Dort werden auch eingesetzte Teile übersetzt.
   */
  function lookup(text, deep) {
    if (!dict) return null;
    const core = text.trim();
    if (!core || !/\p{L}/u.test(core)) return null;
    const cacheKey = (deep ? '1' : '0') + core;
    let out = cache.get(cacheKey);
    if (out === undefined) {
      out = null;
      if (dict[core] !== undefined) {
        out = dict[core];
      } else {
        if (!patterns) buildPatterns();
        // Passen mehrere Muster („+ {0}“ und „{0} Fotos“ auf „+ Fotos“), gewinnt das, dessen
        // eingesetzte Teile selbst bekannt sind oder Zahlen sind.
        let fallback = null;
        for (const pattern of patterns) {
          const match = pattern.re.exec(core);
          if (!match) continue;
          const args = [];
          let clean = true;
          pattern.order.forEach((index, i) => {
            const part = match[i + 1];
            const known = deep ? lookup(part, true) : dict[part.trim()] ?? null;
            if (known === null && !/^[\d.,:\s]+$/.test(part)) clean = false;
            args[index] = known ?? part;
          });
          const candidate = fill(pattern.out, args);
          if (clean) {
            out = candidate;
            break;
          }
          fallback ??= candidate;
        }
        out ??= fallback;
        if (out === null && deep) {
          // Verkettete Fehler: „Was: Warum“.
          const cut = core.indexOf(': ');
          if (cut > 0) {
            const head = core.slice(0, cut);
            const tail = core.slice(cut + 2);
            const a = lookup(head, true);
            const b = lookup(tail, true);
            if (a !== null || b !== null) out = `${a ?? head}: ${b ?? tail}`;
          }
        }
      }
      if (cache.size > 2000) cache.clear();
      cache.set(cacheKey, out);
    }
    return out === null ? null : text.replace(core, () => out);
  }

  /** Übersetzt eine Meldung des Servers samt ihrer eingesetzten Teile. */
  const translate = (text) => (text ? lookup(String(text), true) ?? text : text);

  // ------------------------------------------------------------------ DOM

  const ATTRS = ['title', 'placeholder', 'aria-label', 'alt'];
  const SKIP = new Set(['SCRIPT', 'STYLE', 'TEXTAREA', 'CODE']);
  const done = new WeakMap();

  const skipped = (el) => !el || SKIP.has(el.tagName) || !!el.closest('[translate="no"]');

  function textNode(node) {
    if (done.get(node) === node.nodeValue || skipped(node.parentElement)) return;
    const out = lookup(node.nodeValue, false);
    if (out === null) return;
    done.set(node, out);
    node.nodeValue = out;
  }

  function attribute(el, name) {
    const value = el.getAttribute(name);
    if (!value || skipped(el)) return;
    const out = lookup(value, false);
    if (out !== null && out !== value) el.setAttribute(name, out);
  }

  /** Übersetzt alle Texte und Attribute unterhalb von `root`. */
  function apply(root) {
    if (!dict || !root) return;
    if (root.nodeType === Node.TEXT_NODE) return textNode(root);
    if (root.nodeType !== Node.ELEMENT_NODE && root.nodeType !== Node.DOCUMENT_NODE) return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    nodes.forEach(textNode);
    const scope = root.nodeType === Node.DOCUMENT_NODE ? root.documentElement : root;
    const selector = ATTRS.map((name) => `[${name}]`).join(',');
    if (scope.matches?.(selector)) ATTRS.forEach((name) => attribute(scope, name));
    for (const el of scope.querySelectorAll(selector)) ATTRS.forEach((name) => attribute(el, name));
  }

  /** Übersetzt die Seite und hält sie übersetzt, während sie sich ändert. */
  function watch() {
    if (!dict) return;
    apply(document);
    new MutationObserver((records) => {
      for (const record of records) {
        if (record.type === 'characterData') textNode(record.target);
        else if (record.type === 'attributes') attribute(record.target, record.attributeName);
        else record.addedNodes.forEach(apply);
      }
    }).observe(document.documentElement, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ATTRS,
    });
  }

  /**
   * Gleicht die Sprache mit der Einstellung des Servers ab („auto“, „de“, „en“).
   * Weicht sie ab, merkt sich der Browser die neue Sprache und lädt die Seite neu.
   */
  function sync(setting) {
    const wanted = SUPPORTED.includes(setting) ? setting : browserLang();
    if (wanted === lang) return;
    try {
      localStorage.setItem(STORE_KEY, wanted);
      // Ohne Speicher (privater Modus) bliebe die Seite in einer Schleife: dann nicht neu laden.
      if (localStorage.getItem(STORE_KEY) === wanted) location.reload();
    } catch {
      // Kein Speicher verfügbar: Die Seite bleibt in der Sprache des Browsers.
    }
  }

  document.documentElement.lang = lang;
  window.I18N = { lang, locale, t, translate, apply, watch, sync };
})();
