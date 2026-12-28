#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/28 03:01:00.204535
#+ Revised: 	2026/12/28 03:01:00.204535
# ------------------------------------------------------------------------------

# What the checks of the updater share: a forge on this computer, the installation of a server, and pressing the panel's
# button. update_check.sh and released_update_check.sh read it with `source`, and give it:
#
#   builds    the folder with `renar-test-release`, which signs with a made-up key
#   address   the database's
#
# For a throwaway Linux computer only: it installs into the system. What it started ends with the check.
# shellcheck disable=SC2154  # both are the reader's

forge="$(mktemp -d)"
updates=/var/lib/renar-update
# Where the server listens; a check may move it.
port=8000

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

version() { curl --silent --fail "http://127.0.0.1:$port/" | python3 -c 'import json, sys; print(json.load(sys.stdin)["version"])'; }
said() { python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$updates/status.json" "$1"; }
outcome() { said status; }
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
press() {
    sudo systemctl reset-failed renar-update.service renar-update.path  # more of them than a person would
    sudo -u renar sh -c "echo 'https://attacker.example.org/ ../../x 1.0.0' > $updates/asked/now"
}

# ends_as <outcome> <seconds> [<command>...]: presses, does the command meanwhile, and waits for that update's end.
ends_as() {
    local expected="$1" limit=$((SECONDS + $2)) before
    shift 2
    before="$(said finished_at 2>/dev/null || true)"
    press
    "$@"
    while ((SECONDS < limit)); do
        if [[ "$(said finished_at 2>/dev/null || echo None)" != @(None|"$before") ]]; then
            [[ "$(outcome)" == "$expected" ]] && return
            echo "it ended as '$(outcome)' instead of '$expected'" >&2
            return 1
        fi
        sleep 1
    done
    echo "it didn't end" >&2
    return 1
}

logged() { sudo journalctl --no-pager --output cat --unit renar-update --grep "$1" >/dev/null; }

# ---- the installation, as in "Install the Rust server on Linux" of docs/user-guide.md -------------------------------
# install_server <program>
install_server() {
    sudo install -D -m 0755 "$1" /opt/renar/renar-server
    sudo install -d -m 0700 /etc/renar
    sudo install -m 0600 /dev/null /etc/renar/renar.env
    printf '%s\n' "DATABASE_URL=$address" "SECRET_KEY=$(openssl rand -base64 48)" \
        "UPDATE_FEEDS='[\"https://localhost:8443/latest.json\"]'" | sudo tee /etc/renar/renar.env >/dev/null
    sudo /opt/renar/renar-server units
    sudo systemd-sysusers renar-accounts.conf
    sudo systemd-tmpfiles --create renar-update.conf
    sudo systemctl daemon-reload
    sudo systemctl enable --now renar-server.service renar-update.path
    sudo systemctl enable renar-update-recover.service
}
