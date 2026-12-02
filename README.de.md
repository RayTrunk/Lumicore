# Lumicore

Leichtgewichtiges, selbstgehostetes Dashboard für Smart Mirrors und Wand-Displays.
Eine einzelne Binary, eine SQLite-Datei, kein Node.js, kein Python, kein Docker.

[English version](README.md)

## Starten

```bash
cargo run --release
```

Danach:

- Display: `http://<ip>:8080/` (leitet auf `/display/default` weiter)
- Verwaltung: `http://<ip>:8080/admin`

Ein leeres Display zeigt einen QR-Code, der direkt zur Verwaltung führt.
Beim ersten Öffnen fragt die Verwaltung nach Ort, Zeitzone und einer optionalen
Kalender-Adresse und legt daraus ein Start-Layout mit Uhr, Wetter und Kalender an.

Die Oberfläche gibt es auf Deutsch und Englisch. Sie richtet sich nach der Sprache des
Browsers; unter „Einstellungen“ lässt sich eine Sprache für die Verwaltung und alle
Displays festlegen. Die Übersetzungen stehen in `assets/i18n.js`.

## Installation auf dem Raspberry Pi

Das Skript `deploy/install.sh` richtet Lumicore als Systemdienst ein. Es legt den
Benutzer `lumicore` an, speichert die Daten unter `/var/lib/lumicore` und startet den
Dienst bei jedem Hochfahren.

```bash
# fertige Binary aus dem neuesten Release laden und installieren
curl -fsSLO https://github.com/RayTrunk/Lumicore/releases/latest/download/install.sh
sudo sh install.sh

# oder eine selbst gebaute Binary installieren
sudo sh deploy/install.sh --binary ./lumicore

# zusätzlich Chromium beim Anmelden im Vollbild starten
sudo sh deploy/install.sh --binary ./lumicore --kiosk
```

Weitere Optionen: `--port N`, `--version vX.Y.Z`, `--kiosk BENUTZER` und `--uninstall`
(entfernt Dienst und Binary, die Daten bleiben). Fertige Binaries gibt es für 64-Bit-
und 32-Bit-Systeme ab dem Raspberry Pi 2 sowie für x86-64; der Pi Zero und der Pi 1
werden nicht unterstützt.

Für den Kiosk muss der Desktop automatisch anmelden (`sudo raspi-config`, „System
Options“, „Boot / Auto Login“), und der Bildschirmschoner sollte dort abgeschaltet
sein. Das Protokoll zeigt `journalctl -u lumicore -f`.

## Optionen

| Flag | Umgebungsvariable | Standard | Bedeutung |
| --- | --- | --- | --- |
| `--port` | `LUMICORE_PORT` | `8080` | Port des Webservers |
| `--bind` | `LUMICORE_BIND` | `0.0.0.0` | Bind-Adresse |
| `--db` | `LUMICORE_DB` | `./lumicore.db` | Pfad der SQLite-Datenbank |
| `--kiosk-url [SLUG]` | – | – | Gibt die Display-URL aus und beendet sich |

`LUMICORE_LOG` setzt den Log-Filter, z. B. `LUMICORE_LOG=debug`.

Kiosk-Browser starten, zum Beispiel auf einem Raspberry Pi:

```bash
chromium --kiosk --noerrdialogs "$(lumicore --kiosk-url default)"
```

## Widgets

| Typ | Datenquelle |
| --- | --- |
| `clock` | Läuft im Browser; Zeitzone, 12/24 h, drei Designs |
| `weather` | Open-Meteo, ohne API-Key; Ortssuche in der Verwaltung |
| `calendar` | iCal-Adressen und Kalender aus verbundenen Konten, als Terminliste oder Monatsübersicht |
| `rest_json` | Beliebige JSON-API per GET, mit Headern, JSON-Pfad und Schwellenwert |
| `homeassistant` | Zustände und Messwerte ausgewählter Entitäten, als Liste oder Kacheln |
| `tasks` | Offene Aufgaben oder Einkaufsliste aus verbundenen Konten (CalDAV, Microsoft To Do) |
| `photos` | Diashow aus Fotos, die in der Verwaltung hochgeladen werden |
| `text` | Freier Text in vier Größen |
| `webpage` | Bettet eine Webseite ein, z. B. ein Grafana-Panel; mit Zoom und automatischem Neuladen |
| `feed` | Meldungen aus einem RSS- oder Atom-Feed, als Liste oder einzeln im Wechsel |
| `youtube` | Spielt ein Video, einen Livestream oder eine Playlist von YouTube, standardmäßig ohne Ton und in Endlosschleife |

Die Schrift wird pro Display gewählt. Jedes Widget mit Text kann davon abweichen und eine
eigene Schrift bekommen. Inter, Roboto, Source Serif 4 und JetBrains Mono stecken in der
Binary (SIL Open Font License 1.1, siehe `assets/fonts/`) und sehen deshalb auf jedem Gerät
gleich aus. Enthalten sind die Zeichen lateinischer Schriftsysteme; andere Schriftsysteme
zeigt das Gerät in einer eigenen Schrift.

Fotos werden im Browser auf höchstens 2560 px Kantenlänge verkleinert und liegen danach
in einem Ordner neben der Datenbank (`lumicore.db` → `lumicore.media/`). Erlaubt sind
JPEG, PNG, WebP, GIF und AVIF bis 15 MB, höchstens 200 Fotos pro Widget. Displays laden
die Bilder ohne Anmeldung unter `/media/<zufälliger Name>`.

Ein Display kann bis zu acht Seiten haben. Über dem Raster legt man Seiten an, jedes
Widget liegt auf genau einer davon, und das Display blendet im eingestellten Takt
(„Seitenwechsel“, 5 Sekunden bis 1 Stunde) zur nächsten Seite über. Leere Seiten werden
übersprungen.

Jedes Display kann ein Hintergrundbild bekommen: ein eigenes Foto, das Bild des Tages von
Bing oder das Bild des Tages von Wikimedia Commons. Der Server lädt die Tagesbilder
stündlich nach und liefert sie selbst aus; ein Regler dunkelt das Bild ab, damit die
Schrift lesbar bleibt. Die Bilder von Wikimedia Commons sind frei lizenziert und brauchen
den eingeblendeten Bildnachweis. Die Bilder von Bing sind urheberrechtlich geschützt und
nur als Hintergrund zum privaten Gebrauch gedacht.

Dazu kommen drei Quellen, die täglich ein anderes Bild zu einem Suchbegriff liefern. Jede
verlangt einen eigenen API-Schlüssel, der unter „Einstellungen“ bei „Bildquellen“
eingetragen wird; beim Speichern des Displays prüft Lumicore, ob die Quelle ein Bild liefert.

| Quelle | Schlüssel | Hinweise |
| --- | --- | --- |
| Europeana | Kostenloser „Personal API key“ im Europeana-Konto unter „Manage API keys“ | Nur frei verwendbare Werke (Public Domain, CC0, CC BY, CC BY-SA) aus europäischen Museen und Archiven. Die Bilder liegen bei den Einrichtungen; Dateien über 15 MB werden übersprungen. |
| Flickr | API-Schlüssel aus dem „App Garden“; Flickr vergibt neue Schlüssel nach eigener Angabe nur noch an Pro-Konten | Nur frei lizenzierte Fotos im Querformat. Dieses Produkt nutzt die Flickr-API, ist aber nicht von SmugMug, Inc. unterstützt oder zertifiziert. |
| Unsplash | „Access Key“ einer eigenen Anwendung unter unsplash.com/developers | Unsplash verlangt, dass Bilder direkt von seinen Servern geladen werden; das Display holt das Bild deshalb selbst. Die API-Richtlinien sehen keine automatischen Hintergrundbild-Anwendungen vor. Ob die eigene Nutzung dazu passt, muss jeder selbst prüfen. |

Eine weitere Quelle ist der Bild-Feed: Man trägt die Adresse eines RSS- oder Atom-Feeds ein,
und der Server lädt täglich ein anderes Bild daraus (`media:content`, Anhänge oder das erste
Bild im Text einer Meldung). Der Urheber aus dem Feed erscheint im Bildnachweis. Ob die
Bilder eines Feeds verwendet werden dürfen, muss jeder selbst prüfen; viele Feeds zeigen
urheberrechtlich geschützte Fotos, die höchstens für den privaten Gebrauch taugen.

Fest eingebaut ist außerdem das Archiv der Chromecast-Hintergrundbilder auf luke.lol, das
Lumicore über dessen RSS-Feed liest. Diese Fotos sind urheberrechtlich geschützt und nicht
frei lizenziert; die Quelle ist nur für den privaten Gebrauch gedacht.

Der Browser spricht nicht mit Drittanbietern. Der Server ruft alle Quellen ab, speichert den
letzten gültigen Stand in SQLite und sendet Änderungen per WebSocket an die Displays.
Fällt eine Quelle aus, bleibt der letzte Stand sichtbar.

Es gibt drei Ausnahmen. Beim Webseiten-Widget lädt das Display die eingetragene Adresse
selbst, in einem abgeschotteten Rahmen, der das Display nicht wegnavigieren kann. Seiten,
die das Einbetten verbieten (`X-Frame-Options`, `frame-ancestors`), bleiben leer. Und ein
Hintergrundbild von Unsplash lädt das Display direkt von `images.unsplash.com`. Das
YouTube-Widget lädt den Player von `www.youtube-nocookie.com`; damit erfährt Google die
IP-Adresse des Displays und die Adresse, unter der Lumicore läuft.

## Konten: Kalender, Aufgaben und Home Assistant

Unter „Konten“ lassen sich Kalender-Konten verbinden. Danach wählt jedes Kalender-Widget
aus, welche Kalender es zeigt. iCal-Adressen funktionieren weiterhin und lassen sich mit
Konten mischen; für Google ist die geheime iCal-Adresse der vorgesehene Weg.

**iCloud und andere CalDAV-Server** (Nextcloud, Fastmail, Radicale …): Benutzername und
Passwort genügen. Für iCloud braucht es ein app-spezifisches Passwort, das sich unter
account.apple.com bei „Anmeldung und Sicherheit“ erzeugen lässt. Bei anderen Servern
wird die Server-Adresse angegeben, z. B. `https://cloud.example.org/remote.php/dav`.

**Microsoft 365 und Outlook.com** laufen über Microsoft Graph. Microsoft verlangt dafür
eine eigene App-Registrierung, die einmalig angelegt wird:

1. Im Microsoft Entra Admin Center unter „App-Registrierungen“ eine neue Registrierung
   anlegen und die unterstützten Kontotypen wählen.
2. Unter „Authentifizierung“ die Option „Öffentliche Clientflows zulassen“ aktivieren.
3. Unter „API-Berechtigungen“ die delegierten Microsoft-Graph-Berechtigungen
   `Calendars.Read`, `Tasks.Read` und `User.Read` hinzufügen (`offline_access` fragt
   Lumicore selbst an).
4. Die „Anwendungs-ID (Client)“ in Lumicore eintragen und „Code anfordern“ wählen.
   Lumicore zeigt einen Code, der am Telefon oder Rechner bestätigt wird.

Bei Firmenkonten muss je nach Richtlinie ein Administrator der App zustimmen. Für
nationale Clouds lassen sich die Dienstadressen mit `LUMICORE_MS_LOGIN_URL` und
`LUMICORE_MS_GRAPH_URL` überschreiben.

Dieselben Konten liefern auch Aufgabenlisten für das Aufgaben-Widget: bei CalDAV jede
Liste, die Aufgaben (`VTODO`) fasst, bei Microsoft die Listen aus Microsoft To Do. Die
Erinnerungen von iCloud gehören nicht dazu; Apple bietet sie nicht mehr über CalDAV an.

**Home Assistant** wird mit seiner Adresse (z. B. `http://homeassistant.local:8123`) und
einem langlebigen Zugriffstoken verbunden, das sich im eigenen Profil unter „Sicherheit“
erstellen lässt. Das Home-Assistant-Widget wählt daraus bis zu 40 Entitäten; Lumicore
liest nur und schaltet nichts.

Passwörter und Token liegen unverschlüsselt in der SQLite-Datei und in der Sicherung.
Displays bekommen sie nie zu sehen. Lumicore liest Kalender nur und ändert nichts.

## Sicherung

Unter „Einstellungen“ lässt sich alles als ZIP-Archiv exportieren und wieder importieren
(`GET /api/export`, `POST /api/import`). Das Archiv enthält die Konfiguration als
`lumicore.json` und die hochgeladenen Fotos unter `media/`. Ein Import ersetzt alle
Displays, Widgets und Einstellungen und legt die Fotos wieder ab; verbundene Displays
laden sich danach neu. Die reine `lumicore.json` wird ebenfalls angenommen, dann ohne Fotos.

Das Archiv enthält Kalender-Adressen, Zugangsdaten der Widgets, die API-Schlüssel der
Bildquellen sowie die verbundenen Konten samt Passwörtern und Token, aber nicht das
Admin-Passwort. Der Server baut und liest es im Arbeitsspeicher; eine Sicherung darf
höchstens 1 GB groß sein.

## Sicherheit

Solange kein Passwort gesetzt ist, steht die Verwaltung nur dem Gerät offen, auf dem der
Server läuft (`http://localhost:8080/admin`). Jedes andere Gerät sieht stattdessen eine
Seite, auf der es das Admin-Passwort festlegt; dafür braucht es den Einrichtungscode, den
der Server beim Start ins Protokoll schreibt (Konsolenfenster oder
`journalctl -u lumicore`). Hinter einem Reverse-Proxy gilt auch das Gerät selbst als
„anderes Gerät“. Ändernde Anfragen, die eine fremde Webseite auslöst, weist der Server ab.

Das Passwort lässt sich unter
„Einstellungen“ ändern; mit Passwort zeigt `/admin` eine Anmeldeseite, und die Anmeldung gilt
30 Tage oder bis zum Abmelden. Nach einem Neustart des Servers meldet man sich neu an.
Skripte können `/api` weiterhin mit HTTP Basic Auth ansprechen (Benutzername beliebig).
Displays bleiben ohne Anmeldung erreichbar, erhalten aber keine geheimen
Konfigurationsfelder wie URLs und Header.

Meldungen, Rückfragen und Hinweise zu Eingaben zeigt die Verwaltung selbst an, in ihrer
eigenen Sprache; Dialogfenster des Browsers verwendet sie nicht.

Lumicore spricht nur HTTP. Für Zugriff von außerhalb des Heimnetzes gehört ein
Reverse-Proxy mit TLS davor.

## Cross-Compilation

Es gibt keine C-Systemabhängigkeiten: SQLite wird mitkompiliert, TLS läuft über rustls.

```bash
cargo build --release --target x86_64-unknown-linux-gnu
cargo build --release --target aarch64-unknown-linux-gnu   # Raspberry Pi 64-Bit
cargo build --release --target x86_64-pc-windows-msvc
```

Für `aarch64` wird ein passender C-Cross-Compiler benötigt (z. B. `gcc-aarch64-linux-gnu`),
oder man baut mit [`cross`](https://github.com/cross-rs/cross). Unter Windows wird die
C-Runtime statisch gelinkt (`.cargo/config.toml`); für vollständig statische Linux-Binaries
eignen sich die `*-unknown-linux-musl`-Targets.

Die Release-Binaries entstehen in GitHub Actions (`.github/workflows/release.yml`): Ein
Tag wie `v0.1.0` baut mit `cross` die drei Linux-Targets und die Windows-Binary und
hängt sie samt `install.sh` an das Release.

## Aufbau

```
migrations/0001_init.sql   Datenbankschema
src/main.rs                CLI, Router, eingebettete Assets
src/api.rs                 REST-API der Verwaltung, Anmeldung
src/ws.rs                  WebSocket-Kanal der Displays
src/broker.rs              DataBroker: Abruf-Tasks, Cache, Ereignisse
src/db.rs, models.rs       SQLite-Zugriff und Datentypen
src/widgets/               Widget-Schemata und Datenquellen
assets/                    Display- und Admin-Oberfläche (in die Binary eingebettet)
```

## Tests

```bash
cargo test
```
