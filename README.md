# Lumicore

Leichtgewichtiges, selbstgehostetes Dashboard für Smart Mirrors und Wand-Displays.
Eine einzelne Binary, eine SQLite-Datei, kein Node.js, kein Python, kein Docker.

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
| `calendar` | Eine oder mehrere iCal-Adressen, Wiederholungen werden aufgelöst |
| `rest_json` | Beliebige JSON-API per GET, mit Headern, JSON-Pfad und Schwellenwert |
| `photos` | Diashow aus Fotos, die in der Verwaltung hochgeladen werden |
| `text` | Freier Text in vier Größen |

Fotos werden im Browser auf höchstens 2560 px Kantenlänge verkleinert und liegen danach
in einem Ordner neben der Datenbank (`lumicore.db` → `lumicore.media/`). Erlaubt sind
JPEG, PNG, WebP, GIF und AVIF bis 15 MB, höchstens 200 Fotos pro Widget. Displays laden
die Bilder ohne Anmeldung unter `/media/<zufälliger Name>`.

Der Browser spricht nie mit Drittanbietern. Der Server ruft alle Quellen ab, speichert den
letzten gültigen Stand in SQLite und sendet Änderungen per WebSocket an die Displays.
Fällt eine Quelle aus, bleibt der letzte Stand sichtbar.

## Sicherung

Unter „Einstellungen“ lässt sich alles als ZIP-Archiv exportieren und wieder importieren
(`GET /api/export`, `POST /api/import`). Das Archiv enthält die Konfiguration als
`lumicore.json` und die hochgeladenen Fotos unter `media/`. Ein Import ersetzt alle
Displays, Widgets und Einstellungen und legt die Fotos wieder ab; verbundene Displays
laden sich danach neu. Die reine `lumicore.json` wird ebenfalls angenommen, dann ohne Fotos.

Das Archiv enthält Kalender-Adressen und Zugangsdaten der Widgets, aber nicht das
Admin-Passwort. Der Server baut und liest es im Arbeitsspeicher; eine Sicherung darf
höchstens 1 GB groß sein.

## Sicherheit

Die Verwaltung ist ohne Passwort für jeden im Netzwerk offen. Ein Passwort lässt sich unter
„Einstellungen“ setzen; danach verlangen `/admin` und `/api` HTTP Basic Auth (Benutzername
beliebig). Displays bleiben ohne Anmeldung erreichbar, erhalten aber keine geheimen
Konfigurationsfelder wie URLs und Header.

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
