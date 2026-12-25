#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/25 22:05:14.394768
#+ Revised: 	2026/12/25 22:05:14.394768
# ------------------------------------------------------------------------------

# Starts the built server on an empty database as systemd would, asks it for an answer and stops it with SIGTERM.
# It must answer, and end by itself with status 0 in under 20 seconds. Linux and macOS only.
#
#   rust/scripts/stop_check.sh <renar-server> <address of an empty database>
set -euo pipefail

server="$(realpath "$1")"
port=8017
folder="$(mktemp -d)"
trap 'kill -9 "$pid" 2>/dev/null || true; rm -rf "$folder"' EXIT
cd "$folder"

# A made-up value, only for this run.
SECRET_KEY="$(head -c 32 /dev/urandom | base64)"
export SECRET_KEY DATABASE_URL="$2"
"$server" --host 127.0.0.1 --port "$port" &
pid=$!
for _ in $(seq 60); do
    curl -sf "http://127.0.0.1:$port/" && break
    sleep 0.5
done
curl -sf "http://127.0.0.1:$port/" >/dev/null
echo
echo "memory at rest: $(awk '/VmRSS/ {print $2, $3}' "/proc/$pid/status" 2>/dev/null || echo unknown)"

started=$SECONDS
kill -TERM "$pid"
status=0
wait "$pid" || status=$?
echo "stopped with status $status after $((SECONDS - started)) s"
((status == 0 && SECONDS - started < 20))
