# Lumicore

A lightweight, self-hosted dashboard for smart mirrors and wall displays.
One binary, one SQLite file, no Node.js, no Python, no Docker.

[Deutsche Fassung](README.de.md)

## Quick start

```bash
cargo run --release
```

Then open:

- Display: `http://<ip>:8080/` (redirects to `/display/default`)
- Admin: `http://<ip>:8080/admin`

An empty display shows a QR code that leads straight to the admin interface. On first
use the admin interface asks for a place, a time zone and an optional calendar address
and creates a starter layout with clock, weather and calendar.

The interface is available in English and German. It follows the browser language;
under “Settings” you can fix one language for the admin interface and all displays.

## Installing on a Raspberry Pi

The script `deploy/install.sh` sets Lumicore up as a system service. It creates the user
`lumicore`, keeps the data in `/var/lib/lumicore` and starts the service on every boot.

```bash
# download the binary from the latest release and install it
curl -fsSLO https://github.com/RayTrunk/Lumicore/releases/latest/download/install.sh
sudo sh install.sh

# or install a binary you built yourself
sudo sh deploy/install.sh --binary ./lumicore

# also start Chromium in full screen at login
sudo sh deploy/install.sh --binary ./lumicore --kiosk
```

More options: `--port N`, `--version vX.Y.Z`, `--kiosk USER` and `--uninstall` (removes
the service and the binary, the data stays). Prebuilt binaries exist for 64-bit and
32-bit systems from the Raspberry Pi 2 onwards and for x86-64; the Pi Zero and the Pi 1
are not supported. The messages of the script are in German.

For the kiosk the desktop has to log in automatically (`sudo raspi-config`, “System
Options”, “Boot / Auto Login”), and the screen saver should be switched off there.
`journalctl -u lumicore -f` shows the log.

## Options

| Flag | Environment variable | Default | Meaning |
| --- | --- | --- | --- |
| `--port` | `LUMICORE_PORT` | `8080` | Port of the web server |
| `--bind` | `LUMICORE_BIND` | `0.0.0.0` | Bind address |
| `--db` | `LUMICORE_DB` | `./lumicore.db` | Path of the SQLite database |
| `--kiosk-url [SLUG]` | – | – | Prints the display URL and exits |

`LUMICORE_LOG` sets the log filter, e.g. `LUMICORE_LOG=debug`. Log messages are in German.

Starting a kiosk browser, for example on a Raspberry Pi:

```bash
chromium --kiosk --noerrdialogs "$(lumicore --kiosk-url default)"
```

## Widgets

| Type | Data source |
| --- | --- |
| `clock` | Runs in the browser; time zone, 12/24 h, three designs |
| `weather` | Open-Meteo, no API key; place search in the admin interface |
| `calendar` | iCal addresses and calendars from connected accounts, as an agenda or a month view |
| `rest_json` | Any JSON API via GET, with headers, JSON path and threshold |
| `homeassistant` | States and readings of selected entities, as a list or as tiles |
| `tasks` | Open tasks or a shopping list from connected accounts (CalDAV, Microsoft To Do) |
| `photos` | Slideshow of photos uploaded in the admin interface |
| `text` | Free text in four sizes |
| `webpage` | Embeds a web page, e.g. a Grafana panel; with zoom and automatic reload |
| `feed` | Headlines from an RSS or Atom feed, as a list or one at a time |
| `youtube` | Plays a video, a live stream or a playlist from YouTube, muted and looping by default |

The font is chosen per display. Every widget with text can deviate from it and use a font
of its own. Inter, Roboto, Source Serif 4 and JetBrains Mono are built into the binary (SIL
Open Font License 1.1, see `assets/fonts/`) and therefore look the same on every device.
They cover Latin scripts; other scripts are shown in a font of the device.

Photos are scaled down in the browser to at most 2560 px on the long edge and then live
in a folder next to the database (`lumicore.db` → `lumicore.media/`). JPEG, PNG, WebP,
GIF and AVIF up to 15 MB are accepted, at most 200 photos per widget. Displays load the
images without signing in from `/media/<random name>`.

A display can have up to eight pages. Pages are added above the grid, every widget sits
on exactly one of them, and the display fades to the next page at the configured
interval (“Page change”, 5 seconds to 1 hour). Empty pages are skipped.

Every display can have a background image: your own photo, the Bing image of the day or
the Wikimedia Commons picture of the day. The server fetches the daily images every hour
and serves them itself; a slider dims the image so the text stays readable. The images
from Wikimedia Commons are freely licensed and need the credit that is shown. The images
from Bing are copyrighted and only meant as wallpaper for private use.

Three more sources deliver a different image for a search term every day. Each one
requires an API key of your own, entered under “Settings”, “Image sources”; when you save
the display, Lumicore checks that the source delivers an image.

| Source | Key | Notes |
| --- | --- | --- |
| Europeana | Free “Personal API key” in your Europeana account under “Manage API keys” | Only freely reusable works (public domain, CC0, CC BY, CC BY-SA) from European museums and archives. The images are hosted by the institutions; files over 15 MB are skipped. |
| Flickr | API key from the “App Garden”; according to Flickr, new keys are only issued to Pro accounts | Only freely licensed landscape photos. This product uses the Flickr API but is not endorsed or certified by SmugMug, Inc. |
| Unsplash | “Access Key” of your own application at unsplash.com/developers | Unsplash requires images to be loaded directly from its servers, so the display fetches the image itself. The API guidelines do not intend automated wallpaper applications. Whether your use fits them is for you to check. |

One more source is the image feed: you enter the address of an RSS or Atom feed and the
server downloads a different picture from it every day (`media:content`, enclosures or the
first image in an entry's text). The author named in the feed appears in the credit.
Whether the pictures of a feed may be used is for you to check; many feeds show copyrighted
photos that are at most suitable for private use.

Also built in is the archive of Chromecast backdrop images at luke.lol, which Lumicore
reads through its RSS feed. These photos are copyrighted and not freely licensed; the
source is meant for private use only.

The browser does not talk to third parties. The server fetches all sources, stores the
last valid state in SQLite and pushes changes to the displays over a WebSocket. If a
source fails, the last state stays visible.

There are three exceptions. With the web page widget the display loads the configured
address itself, in a sandboxed frame that cannot navigate the display away. Pages that
forbid embedding (`X-Frame-Options`, `frame-ancestors`) stay blank. And a background image
from Unsplash is loaded by the display directly from `images.unsplash.com`. The YouTube
widget loads the player from `www.youtube-nocookie.com`; Google thereby learns the IP
address of the display and the address Lumicore runs at.

## Accounts: calendars, tasks and Home Assistant

Calendar accounts are connected under “Accounts”. Each calendar widget then picks the
calendars it shows. iCal addresses still work and can be mixed with accounts; for Google
the secret iCal address is the intended way.

**iCloud and other CalDAV servers** (Nextcloud, Fastmail, Radicale …): a user name and a
password are enough. iCloud needs an app-specific password, which you create at
account.apple.com under “Sign-In and Security”. For other servers you enter the server
address, e.g. `https://cloud.example.org/remote.php/dav`.

**Microsoft 365 and Outlook.com** go through Microsoft Graph. Microsoft requires an app
registration of your own, which you create once:

1. In the Microsoft Entra admin center, create a new registration under “App
   registrations” and choose the supported account types.
2. Under “Authentication”, enable “Allow public client flows”.
3. Under “API permissions”, add the delegated Microsoft Graph permissions
   `Calendars.Read`, `Tasks.Read` and `User.Read` (Lumicore requests `offline_access`
   itself).
4. Enter the “Application (client) ID” in Lumicore and choose “Request code”. Lumicore
   shows a code that you confirm on your phone or computer.

For work accounts an administrator may have to consent to the app, depending on policy.
For national clouds the service addresses can be overridden with `LUMICORE_MS_LOGIN_URL`
and `LUMICORE_MS_GRAPH_URL`.

The same accounts also provide task lists for the tasks widget: with CalDAV every list
that holds tasks (`VTODO`), with Microsoft the lists from Microsoft To Do. iCloud
Reminders are not among them; Apple no longer offers them over CalDAV.

**Home Assistant** is connected with its address (e.g. `http://homeassistant.local:8123`)
and a long-lived access token, which you create in your profile under “Security”. The
Home Assistant widget picks up to 40 entities from it; Lumicore only reads and switches
nothing.

Passwords and tokens are stored unencrypted in the SQLite file and in the backup.
Displays never get to see them. Lumicore only reads calendars and changes nothing.

## Backup

Under “Settings” everything can be exported as a ZIP archive and imported again
(`GET /api/export`, `POST /api/import`). The archive contains the configuration as
`lumicore.json` and the uploaded photos under `media/`. An import replaces all displays,
widgets and settings and puts the photos back; connected displays then reload. The bare
`lumicore.json` is accepted as well, without photos.

The archive contains calendar addresses, the credentials of the widgets, the API keys of
the image sources and the connected accounts with their passwords and tokens, but not the
admin password. The server builds
and reads it in memory; a backup may be at most 1 GB.

## Security

As long as no password is set, the admin interface is open only to the device the server
runs on (`http://localhost:8080/admin`). Every other device sees a page for setting the
admin password instead; that takes the setup code the server writes to its log at startup
(console window or `journalctl -u lumicore`). Behind a reverse proxy the device itself
counts as “another device” too. The server rejects state-changing requests triggered by
a foreign website.

The password can be changed under “Settings”; with a password `/admin` shows a sign-in
page, and the sign-in
lasts 30 days or until you sign out. After a server restart you sign in again. Scripts
can still call `/api` with HTTP Basic Auth (any user name). Displays stay reachable
without signing in but never receive secret configuration fields such as URLs and headers.

Messages, confirmations and hints about input are shown by the admin interface itself, in
its own language; it does not use the browser's dialog boxes.

Lumicore only speaks HTTP. For access from outside the home network, put a reverse proxy
with TLS in front of it.

## Cross-compilation

There are no C system dependencies: SQLite is compiled in, TLS runs on rustls.

```bash
cargo build --release --target x86_64-unknown-linux-gnu
cargo build --release --target aarch64-unknown-linux-gnu   # Raspberry Pi 64-bit
cargo build --release --target x86_64-pc-windows-msvc
```

`aarch64` needs a matching C cross compiler (e.g. `gcc-aarch64-linux-gnu`), or you build
with [`cross`](https://github.com/cross-rs/cross). On Windows the C runtime is linked
statically (`.cargo/config.toml`); for fully static Linux binaries use the
`*-unknown-linux-musl` targets.

The release binaries are built by GitHub Actions (`.github/workflows/release.yml`): a tag
such as `v0.1.0` builds the three Linux targets with `cross` plus the Windows binary and
attaches them to the release together with `install.sh`.

## Layout of the code

```
migrations/                Database schema
src/main.rs                CLI, router, embedded assets
src/api.rs                 REST API of the admin interface, sign-in
src/ws.rs                  WebSocket channel of the displays
src/broker.rs              Data broker: fetch tasks, cache, events
src/db.rs, models.rs       SQLite access and data types
src/accounts.rs            Connected accounts (CalDAV, Microsoft, Home Assistant)
src/widgets/               Widget schemas and data sources
assets/                    Display and admin interface (embedded in the binary)
assets/i18n.js             Translations of the interface
```

Code comments and the texts in the source are German; `assets/i18n.js` maps each German
text to its translation. To add a language, add a table to `DICTS` there, list it in
`SUPPORTED` and in `LANGUAGES` in `src/api.rs`, and add an option to the language field
in `assets/admin.html`.

## Tests

```bash
cargo test
```

## License

MIT, see [LICENSE](LICENSE).
