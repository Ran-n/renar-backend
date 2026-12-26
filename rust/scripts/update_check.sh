#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/26 00:46:09.984389
#+ Revised: 	2026/12/26 01:02:49.986642
# ------------------------------------------------------------------------------

# Installs the server with systemd as the user guide says, and updates it with the units, from a forge on this
# computer: a good release, one that isn't what was signed, one that changes the database and doesn't start, and one
# during which the updater is killed. For a throwaway Linux computer with systemd only: it installs into the system.
#
#   rust/scripts/update_check.sh <folder> <address of an empty database>
#
# The folder holds `old` and `new`, two builds of the server that trust the made-up key of renar-test-release, `new`
# with version 999.0.0, and `renar-test-release` itself.
set -euo pipefail

builds="$(realpath "$1")"
address="$2"
forge="$(mktemp -d)"
updates=/var/lib/renar-update

ended() {
    local status=$?
    if ((status != 0)); then
        cat "$updates/status.json" || true
        sudo journalctl --no-pager --lines 200 --unit renar-server --unit renar-update --unit renar-update-recover \
            --unit renar-update.path || true
    fi
    kill "$serving" 2>/dev/null || true
    rm -rf "$forge"
}
serving=
trap ended EXIT

version() { curl --silent --fail http://127.0.0.1:8000/ | python3 -c 'import json, sys; print(json.load(sys.stdin)["version"])'; }
outcome() { python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["status"])' "$updates/status.json"; }
query() { psql --no-psqlrc --tuples-only --no-align "$address" --command "$1"; }

# until_is <seconds> <expected> <command...>
until_is() {
    local limit=$((SECONDS + $1)) expected="$2" said=
    shift 2
    while ((SECONDS < limit)); do
        said="$("$@" 2>/dev/null || true)"
        [[ "$said" == "$expected" ]] && return
        sleep 1
    done
    echo "'$*' said '$said' instead of '$expected'" >&2
    return 1
}

# ---- a forge, over HTTPS as every real one -------------------------------------------------------------------------
certificate() {
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=a made-up authority" \
        -addext "basicConstraints=critical,CA:TRUE" -keyout "$forge/ca.key" -out "$forge/ca.crt"
    openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" -keyout "$forge/forge.key" -out "$forge/forge.csr"
    printf 'subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\n' >"$forge/names"
    openssl x509 -req -days 2 -in "$forge/forge.csr" -CA "$forge/ca.crt" -CAkey "$forge/ca.key" -CAcreateserial \
        -extfile "$forge/names" -out "$forge/forge.crt"
    sudo cp "$forge/ca.crt" /usr/local/share/ca-certificates/renar-update-check.crt
    sudo update-ca-certificates
}

serve() {
    mkdir "$forge/files"
    python3 - "$forge" <<'PYTHON' &
import functools, http.server, ssl, sys

folder = sys.argv[1]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=f"{folder}/files")
server = http.server.ThreadingHTTPServer(("127.0.0.1", 8443), handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(f"{folder}/forge.crt", f"{folder}/forge.key")
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
PYTHON
    serving=$!
}

# publish <version> <program>: makes it the newest release, signed.
publish() {
    local name="renar-server-$1-linux-x86_64"
    cp "$2" "$forge/files/$name"
    "$builds/renar-test-release" sign "$1" "$forge/files/$name"
    python3 - "$1" "$name" >"$forge/files/latest.json" <<'PYTHON'
import json, sys

version, name = sys.argv[1:]
files = [name, f"{name}.b3", f"{name}.minisig"]
assets = [{"name": file, "browser_download_url": f"https://localhost:8443/{file}"} for file in files]
print(json.dumps({"tag_name": f"v{version}", "html_url": "", "body": "", "assets": assets}))
PYTHON
}

# What the panel's button does, as the account the server has. What it writes must not matter.
press() { sudo -u renar sh -c "echo 'https://attacker.example.org/ ../../x 1.0.0' > $updates/asked/now"; }

# ---- the installation, as in "Install the Rust server on Linux" of docs/user-guide.md -------------------------------
install_server() {
    sudo useradd --system --home-dir /var/lib/renar --shell /usr/sbin/nologin renar
    sudo install -D -m 0755 "$builds/old" /opt/renar/renar-server
    sudo install -d -m 0700 /etc/renar
    sudo install -m 0600 /dev/null /etc/renar/renar.env
    printf '%s\n' "DATABASE_URL=$address" "SECRET_KEY=$(openssl rand -base64 48)" \
        "UPDATE_FEEDS='[\"https://localhost:8443/latest.json\"]'" | sudo tee /etc/renar/renar.env >/dev/null
    sudo /opt/renar/renar-server units
    sudo systemd-tmpfiles --create renar-update.conf
    sudo systemctl daemon-reload
    sudo systemctl enable --now renar-server.service renar-update.path
    sudo systemctl enable renar-update-recover.service
}

# A release that says it needs another database, changes it with the given command, and never serves.
broken() {
    cat >"$forge/broken" <<PROGRAM
#!/bin/sh
case "\${1:-}" in
schema) echo '{"version": "$1", "revision": "update_check", "from": ["$revision", "update_check"]}' ;;
migrate) $2 ;;
*) exit 1 ;;
esac
PROGRAM
    chmod 755 "$forge/broken"
}

certificate
serve
install_server
old="$(/opt/renar/renar-server schema | python3 -c 'import json, sys; print(json.load(sys.stdin)["version"])')"
until_is 60 "$old" version
revision="$(query 'SELECT version_num FROM alembic_version')"
sudo renar tester-list

echo "== the server's account can't touch what the updater relies on"
for place in /opt/renar/x /opt/renar/renar-server "$updates/x" "$updates/status.json"; do
    if sudo -u renar sh -c "echo x >> $place" 2>/dev/null; then
        echo "renar can write $place" >&2
        exit 1
    fi
done

echo "== a program that isn't what was signed is refused, and the server doesn't notice"
publish 999.0.0 "$builds/new"
echo "one more line" >>"$forge/files/renar-server-999.0.0-linux-x86_64"
process="$(systemctl show --property MainPID --value renar-server)"
press
until_is 120 refused outcome
[[ "$(systemctl show --property MainPID --value renar-server)" == "$process" ]]
[[ "$(version)" == "$old" ]]

echo "== nothing is installed where another account may write"
publish 999.0.0 "$builds/new"
sudo chmod o+w /opt/renar
if sudo renar update; then
    echo "it updated all the same" >&2
    exit 1
fi
[[ "$(version)" == "$old" && "$(outcome)" == refused ]]
sudo chmod o-w /opt/renar

echo "== a good release"
press
until_is 180 ok outcome
[[ "$(version)" == 999.0.0 ]]
[[ "$(sudo find "$updates/backups" -name 'renar-*.dump' | wc -l)" == 1 ]]
if sudo -u renar ls "$updates/backups" 2>/dev/null; then
    echo "renar can read the dumps" >&2
    exit 1
fi

echo "== one that changes the database and doesn't start is taken back, with the database"
change="psql --no-psqlrc --set ON_ERROR_STOP=1 --single-transaction \"\$DATABASE_URL\" \
    --command \"ALTER TABLE users DROP COLUMN email CASCADE\" \
    --command \"UPDATE alembic_version SET version_num = 'update_check'\""
broken 999.1.0 "$change"
publish 999.1.0 "$forge/broken"
press
until_is 300 rolled_back outcome
[[ "$(version)" == 999.0.0 ]]
[[ "$(query 'SELECT version_num FROM alembic_version')" == "$revision" ]]
query 'SELECT count(email) FROM users'
sudo journalctl --no-pager --unit renar-update --grep 'restoring the database' >/dev/null

echo "== the updater is killed in the middle, and the rest is undone at once"
broken 999.2.0 "touch $updates/is-in-the-middle; sleep 600"
publish 999.2.0 "$forge/broken"
press
until_is 120 yes sh -c "test -e $updates/is-in-the-middle && echo yes"
sudo systemctl kill --signal KILL renar-update.service
until_is 180 rolled_back outcome
until_is 60 999.0.0 version
[[ ! -e "$updates/journal.json" ]]
systemctl is-active renar-server.service

echo "== by hand, with nothing newer"
publish 999.0.0 "$builds/new"
sudo renar update
[[ "$(outcome)" == current ]]
echo "all is well"
