#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/26 00:46:09.984389
#+ Revised: 	2026/12/28 03:01:12.959646
# ------------------------------------------------------------------------------

# Installs the server with systemd as the user guide says, and updates it with the units, from a forge on this
# computer: good releases, bad ones, and what else only a real systemd shows. For a throwaway Linux computer only: it
# installs into the system.
#
#   rust/scripts/update_check.sh <folder> <address of an empty database>
#
# The folder holds `old` and `new`, two builds of the server that trust the made-up key of renar-test-release, `new`
# with version 999.0.0, and `renar-test-release` itself.
set -euo pipefail

builds="$(realpath "$1")"
address="$2"
# shellcheck source=rust/scripts/update_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/update_lib.sh"

# invent <version> <revision> <what migrating does> <what serving does>: a release that isn't a server.
invent() {
    cat >"$forge/invented" <<PROGRAM
#!/bin/sh
case "\${1:-}" in
schema) echo '{"version": "$1", "revision": "$2", "from": ["$revision", "$2"]}' ;;
migrate) $3 ;;
*) $4 ;;
esac
PROGRAM
    chmod 755 "$forge/invented"
    publish "$1" "$forge/invented"
}

# wrap <program> <command>: puts a script before one of PostgreSQL's programs, which says who runs it and tries what
# that account mustn't do.
wrap() {
    sudo tee "/usr/local/bin/$1" >/dev/null <<PROGRAM
#!/bin/sh
echo "$1 runs as \$(id -un)" >&2
for place in /opt/renar $updates $updates/asked $updates/backups /etc/systemd/system; do
    if touch "\$place/x" 2>/dev/null; then echo "$1 can write in \$place" >&2; fi
done
if [ -n "\${SECRET_KEY:-}\${DATABASE_URL:-}" ]; then echo "$1 has the server's secrets" >&2; fi
case "\$*" in *assword=*) echo "$1 has the password as an argument" >&2 ;; esac
$2
PROGRAM
    sudo chmod 755 "/usr/local/bin/$1"
}

certificate
serve
install_server "$builds/old"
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
ends_as refused 120 true
[[ "$(said failed_step)" == download ]]
[[ "$(systemctl show --property MainPID --value renar-server)" == "$process" ]]
[[ "$(version)" == "$old" ]]

echo "== nothing is installed where another account may write"
publish 999.0.0 "$builds/new"
sudo chmod o+w /opt/renar
if sudo renar update; then
    echo "it updated all the same" >&2
    exit 1
fi
[[ "$(version)" == "$old" ]]
sudo chmod o-w /opt/renar

echo "== a server that isn't where the updater looks is left alone"
sudo mkdir -p /etc/systemd/system/renar-server.service.d
printf '[Service]\nExecStart=\nExecStart=/opt/renar/renar-server --port 8100\n' |
    sudo tee /etc/systemd/system/renar-server.service.d/port.conf >/dev/null
sudo systemctl daemon-reload
sudo systemctl restart renar-server
port=8100
until_is 60 "$old" version
ends_as refused 120 true
[[ "$(said failed_step)" == server ]]
[[ "$(version)" == "$old" ]]

echo "== the one place that says where it is counts for both"
sudo rm -r /etc/systemd/system/renar-server.service.d
echo "SERVER_PORT=$port" | sudo tee -a /etc/renar/renar.env >/dev/null
sudo systemctl daemon-reload
sudo systemctl restart renar-server
until_is 60 "$old" version

echo "== a client of PostgreSQL that could be made to run commands is refused before anything changes"
drop="/usr/bin/psql --no-psqlrc --set ON_ERROR_STOP=1 --single-transaction \"\$DATABASE_URL\" \
    --command \"ALTER TABLE users DROP COLUMN email CASCADE\" \
    --command \"UPDATE alembic_version SET version_num = 'update_check'\""
wrap pg_restore "/usr/bin/pg_restore \"\$@\" | grep -v '^.restrict '"
process="$(systemctl show --property MainPID --value renar-server)"
invent 999.0.0 update_check "$drop" "exit 1"
ends_as refused 120 true
[[ "$(said failed_step)" == backup && "$(said error)" == *CVE-2025-8714* ]]
[[ "$(systemctl show --property MainPID --value renar-server)" == "$process" ]]
for program in pg_dump pg_restore psql; do
    wrap "$program" "exec /usr/bin/$program \"\$@\""
done

echo "== a good release"
publish 999.0.0 "$builds/new"
ends_as ok 180 true
[[ "$(version)" == 999.0.0 ]]
[[ "$(sudo find "$updates/backups" -name 'renar-*.dump' | wc -l)" == 1 ]]
if sudo -u renar ls "$updates/backups" 2>/dev/null; then
    echo "renar can read the dumps" >&2
    exit 1
fi

echo "== nobody else can write what the updater made, whatever the folder gives to new files"
open="$(sudo find /opt/renar "$updates" -path "$updates/asked" -prune -o -perm /022 -print)"
[[ -z "$open" ]] || { echo "open to others: $open" >&2; exit 1; }

echo "== one that changes the database and doesn't start is taken back, with the database"
invent 999.1.0 update_check "$drop" "exit 1"
ends_as rolled_back 300 true
[[ "$(version)" == 999.0.0 ]]
[[ "$(query 'SELECT version_num FROM alembic_version')" == "$revision" ]]
query 'SELECT count(email) FROM users'
logged 'restoring the database'
sudo test -f "$updates/backups/$(said kept)"

echo "== PostgreSQL's programs ran as an account that may do nothing"
for program in pg_dump pg_restore psql; do
    logged "$program runs as renar-postgres"
done
for wrong in 'runs as root' 'can write in' "has the server's secrets" 'has the password'; do
    if logged "$wrong"; then
        echo "one of them $wrong" >&2
        exit 1
    fi
done
sudo rm /usr/local/bin/pg_dump /usr/local/bin/pg_restore /usr/local/bin/psql

echo "== an answer from another account's program doesn't count"
# It takes the port as soon as the server has left it, says what the updater hopes for, and goes after a minute.
impostor() {
    sudo -u nobody python3 - "$port" <<'PYTHON' 2>&1 | cat >"$forge/impostor" &
import http.server, sys, threading, time

class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"status": "ok", "version": "999.1.1"}')

while True:
    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Answer)
        break
    except OSError:
        time.sleep(0.05)
threading.Timer(60, server.shutdown).start()
server.serve_forever()
PYTHON
}
invent 999.1.1 "$revision" "exit 1" "exec sleep 600"
ends_as rolled_back 300 impostor
grep '"GET / HTTP/1.1" 200' "$forge/impostor" >/dev/null  # it was asked, and not believed
[[ "$(said failed_step)" == verify ]]
[[ "$(version)" == 999.0.0 ]]

echo "== the updater is killed in the middle, and the rest is undone at once"
invent 999.2.0 update_check "touch $updates/is-in-the-middle; sleep 600" "exit 1"
kill_it() {
    until_is 120 yes sh -c "test -e $updates/is-in-the-middle && echo yes"
    sudo systemctl kill --signal KILL renar-update.service
}
ends_as rolled_back 300 kill_it
until_is 60 999.0.0 version
sudo test ! -e "$updates/journal.json"
systemctl is-active renar-server.service

echo "== by hand, with nothing newer"
publish 999.0.0 "$builds/new"
sudo renar update
[[ "$(outcome)" == current ]]
echo "all is well"
