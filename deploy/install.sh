#!/bin/sh
# Installiert Lumicore als Systemdienst, z. B. auf einem Raspberry Pi.
#
#   sudo sh install.sh                       neueste Version von GitHub laden
#   sudo sh install.sh --binary ./lumicore   eine vorhandene Binary installieren
#   sudo sh install.sh --kiosk               zusätzlich den Browser im Vollbild starten
#   sudo sh install.sh --uninstall           Dienst und Binary entfernen (Daten bleiben)
#
# Optionen: --port N (Standard 8080), --version vX.Y.Z, --kiosk [BENUTZER]
# LUMICORE_REPO=besitzer/name legt fest, von welchem GitHub-Projekt geladen wird.

set -eu

REPO="${LUMICORE_REPO:-}"
BIN=/usr/local/bin/lumicore
UNIT=/etc/systemd/system/lumicore.service
DEFAULTS=/etc/default/lumicore
DATA=/var/lib/lumicore
PORT=8080
VERSION=latest
BINARY=""
KIOSK=""
UNINSTALL=""

say() { printf '%s\n' "$*"; }
die() { printf 'Fehler: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --binary) [ $# -ge 2 ] || die "--binary braucht einen Pfad"; BINARY="$2"; shift 2 ;;
        --port) [ $# -ge 2 ] || die "--port braucht eine Zahl"; PORT="$2"; shift 2 ;;
        --version) [ $# -ge 2 ] || die "--version braucht eine Angabe wie v0.1.0"; VERSION="$2"; shift 2 ;;
        --kiosk)
            KIOSK="${SUDO_USER:-}"
            # Ein folgender Wert ohne führende Striche ist der Benutzer für den Kiosk.
            if [ $# -ge 2 ] && [ "${2#--}" = "$2" ]; then KIOSK="$2"; shift; fi
            shift ;;
        --uninstall) UNINSTALL=1; shift ;;
        -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "Unbekannte Option: $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "Bitte mit sudo ausführen"
command -v systemctl >/dev/null 2>&1 || die "Dieses Skript braucht systemd"
case "$PORT" in ''|*[!0-9]*) die "Der Port muss eine Zahl sein" ;; esac

kiosk_home() { getent passwd "$1" | cut -d: -f6; }

if [ -n "$UNINSTALL" ]; then
    systemctl disable --now lumicore.service >/dev/null 2>&1 || true
    rm -f "$UNIT" "$BIN" "$DEFAULTS"
    systemctl daemon-reload
    for home in /home/*; do
        rm -f "$home/.config/autostart/lumicore-kiosk.desktop"
    done
    say "Lumicore ist entfernt. Die Daten liegen weiter in $DATA."
    say "Endgültig löschen: sudo rm -rf $DATA && sudo userdel lumicore"
    exit 0
fi

# ------------------------------------------------------------------ Binary

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

if [ -n "$BINARY" ]; then
    [ -f "$BINARY" ] || die "Datei nicht gefunden: $BINARY"
    cp "$BINARY" "$TMP/lumicore"
else
    case "$(uname -m)" in
        aarch64|arm64) TARGET=aarch64-unknown-linux-musl ;;
        armv7l) TARGET=armv7-unknown-linux-musleabihf ;;
        x86_64|amd64) TARGET=x86_64-unknown-linux-musl ;;
        *) die "Für $(uname -m) gibt es keine fertige Binary. Selbst bauen und mit --binary installieren." ;;
    esac
    [ -n "$REPO" ] || die "Kein GitHub-Projekt angegeben. LUMICORE_REPO=besitzer/name setzen oder --binary verwenden."
    if [ "$VERSION" = latest ]; then
        URL="https://github.com/$REPO/releases/latest/download/lumicore-$TARGET.tar.gz"
    else
        URL="https://github.com/$REPO/releases/download/$VERSION/lumicore-$TARGET.tar.gz"
    fi
    say "Lade $URL"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$URL" -o "$TMP/lumicore.tar.gz" || die "Download fehlgeschlagen"
    elif command -v wget >/dev/null 2>&1; then
        wget -q "$URL" -O "$TMP/lumicore.tar.gz" || die "Download fehlgeschlagen"
    else
        die "Weder curl noch wget gefunden"
    fi
    tar -xzf "$TMP/lumicore.tar.gz" -C "$TMP" lumicore || die "Das Archiv enthält keine Binary"
fi

chmod 755 "$TMP/lumicore"
"$TMP/lumicore" --version >/dev/null 2>&1 || die "Die Binary läuft auf diesem Gerät nicht (falsche Architektur?)"

# ------------------------------------------------------------------ Dienst

if ! id lumicore >/dev/null 2>&1; then
    useradd --system --home-dir "$DATA" --shell /usr/sbin/nologin lumicore
fi

# Vor dem Ersetzen anhalten: eine laufende Binary lässt sich nicht überschreiben.
systemctl stop lumicore.service >/dev/null 2>&1 || true
install -m 755 "$TMP/lumicore" "$BIN"
printf 'LUMICORE_PORT=%s\n' "$PORT" > "$DEFAULTS"

cat > "$UNIT" <<EOF
[Unit]
Description=Lumicore Smart-Display-Server
Documentation=https://github.com/${REPO:-lumicore}
Wants=network-online.target
After=network-online.target

[Service]
ExecStart=$BIN --db $DATA/lumicore.db
EnvironmentFile=-$DEFAULTS
User=lumicore
Group=lumicore
StateDirectory=lumicore
WorkingDirectory=$DATA
Restart=on-failure
RestartSec=3

# Der Dienst braucht nur das Netzwerk und sein Datenverzeichnis.
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
RestrictNamespaces=true
LockPersonality=true
SystemCallArchitectures=native

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now lumicore.service

# Warten, bis der Server antwortet.
READY=""
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
    if command -v curl >/dev/null 2>&1; then
        curl -fs "http://127.0.0.1:$PORT/healthz" >/dev/null 2>&1 && READY=1 && break
    else
        wget -q -O /dev/null "http://127.0.0.1:$PORT/healthz" 2>/dev/null && READY=1 && break
    fi
    sleep 1
done
[ -n "$READY" ] || die "Der Dienst antwortet nicht. Protokoll: journalctl -u lumicore -n 50"

# ------------------------------------------------------------------- Kiosk

if [ -n "$KIOSK" ]; then
    HOME_DIR="$(kiosk_home "$KIOSK")"
    [ -n "$HOME_DIR" ] && [ -d "$HOME_DIR" ] || die "Benutzer für den Kiosk nicht gefunden: $KIOSK"
    BROWSER=""
    for candidate in chromium-browser chromium; do
        if command -v "$candidate" >/dev/null 2>&1; then BROWSER="$candidate"; break; fi
    done
    if [ -z "$BROWSER" ]; then
        BROWSER=chromium
        say "Hinweis: Chromium ist nicht installiert. Nachholen mit: sudo apt install chromium"
    fi
    mkdir -p "$HOME_DIR/.config/autostart"
    # Der Browser startet erst, wenn der Server antwortet; sonst zeigt er eine Fehlerseite.
    cat > "$HOME_DIR/.config/autostart/lumicore-kiosk.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Lumicore Kiosk
Exec=sh -c 'until curl -fs http://127.0.0.1:$PORT/healthz >/dev/null 2>&1; do sleep 1; done; exec $BROWSER --kiosk --noerrdialogs --disable-infobars --disable-session-crashed-bubble --no-first-run --password-store=basic http://127.0.0.1:$PORT/'
X-GNOME-Autostart-enabled=true
EOF
    chown -R "$KIOSK": "$HOME_DIR/.config/autostart"
    say "Kiosk eingerichtet für $KIOSK. Er startet bei der nächsten Anmeldung am Desktop."
    say "Damit das ohne Tastatur geschieht, muss der Desktop automatisch anmelden"
    say "(Raspberry Pi OS: sudo raspi-config, System Options, Boot / Auto Login)."
fi

ADDRESS="$(hostname -I 2>/dev/null | awk '{print $1}')"
say ""
say "Lumicore läuft."
say "  Verwaltung: http://${ADDRESS:-127.0.0.1}:$PORT/admin"
say "  Display:    http://${ADDRESS:-127.0.0.1}:$PORT/"
say "  Protokoll:  journalctl -u lumicore -f"
