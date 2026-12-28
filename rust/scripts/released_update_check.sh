#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/28 03:01:00.563508
#+ Revised: 	2026/12/28 03:01:55.743933
# ------------------------------------------------------------------------------

# Whether the released 0.34.0 can update itself to this build: it leads the update, with its own updater and its own
# units, and this build changes the database. What people have must still be there afterwards, and also when the new
# server doesn't start and 0.34.0 comes back. For a throwaway Linux computer only: it installs into the system.
#
#   rust/scripts/released_update_check.sh <folder> <address of an empty database>
#
# The folder holds `new`, this build with version 999.0.0, which trusts the made-up key of renar-test-release, and
# `renar-test-release` itself. The commit has the real public keys, also when the files here have the made-up one.
#
# 0.34.0 is downloaded from GitHub and its signature checked. It only installs what the real key signed, and that key is
# on no computer of GitHub's. So one thing is changed in the copy that runs here: the public key in it becomes the
# made-up one, which is as long. Everything else is the program that was released.
set -euo pipefail

builds="$(realpath "$1")"
address="$2"
# shellcheck source=rust/scripts/update_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/update_lib.sh"

released=0.34.0
name="renar-server-$released-linux-x86_64"
# Where the updater's unit can read it: it sees no home folder and has a /tmp of its own.
apart=/opt/renar-check

# download_released: the program as it was released, and what shows that it is.
download_released() {
    local file key said
    for file in "$name" "$name.minisig"; do
        curl --silent --show-error --fail --location --retry 3 --output "$forge/$file" \
            "https://github.com/Ran-n/renar-backend/releases/download/v$released/$file"
    done
    key="$(real_key)"
    said="$(minisign -V -m "$forge/$name" -P "$key")"
    # A good signature of another file or version would be no proof.
    grep --fixed-strings "Trusted comment: renar-backend-release-v2 version:$released file:$name blake3:" <<<"$said"
}

# The first of the two keys, which signs the releases.
real_key() {
    git -C "$(dirname "${BASH_SOURCE[0]}")" show HEAD:./../crates/outside/forges/data/release_keys.txt |
        grep --max-count 1 '^RW'
}

# trust_made_up_key: writes the copy of it that trusts the made-up key.
trust_made_up_key() {
    python3 - "$forge/$name" "$builds/trusting" "$(real_key)" "$("$builds/renar-test-release" key)" <<'PYTHON'
import sys

released, trusting, real, made_up = sys.argv[1:]
real, made_up = real.encode(), made_up.strip().encode()
with open(released, "rb") as file:
    program = file.read()
assert len(real) == len(made_up), "the keys differ in length"
assert program.count(real) == 1, f"the real key is there {program.count(real)} times"
with open(trusting, "wb") as file:
    file.write(program.replace(real, made_up))
PYTHON
}

# What a program says it needs: needed <program> <name>
needed() { "$1" schema | python3 -c 'import json, sys; print(json.load(sys.stdin)[sys.argv[1]])' "$2"; }

# Two people, one of whom follows the other, and a series one of them watches.
add_people() {
    sudo renar user-create ada ada@example.com --generate-password >/dev/null
    sudo renar user-create bea bea@example.com --generate-password >/dev/null
    psql --no-psqlrc --quiet --set ON_ERROR_STOP=1 "$address" <<'SQL'
INSERT INTO follows (follower_id, followed_id, created_at)
    SELECT ada.id, bea.id, now() FROM users ada, users bea WHERE ada.username = 'ada' AND bea.username = 'bea';
INSERT INTO titles (media_type, title, created_at, updated_at) VALUES ('tv_show', 'A made-up series', now(), now());
INSERT INTO media_items (user_id, title_id, status, rating, notes, episodes_watched, is_favorite, created_at, updated_at)
    SELECT users.id, titles.id, 'watching', 80, 'as it was', 2, false, now(), now() FROM users, titles
    WHERE username = 'ada';
INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    SELECT id, 1, number, now() FROM media_items, generate_series(1, 2) AS number;
SQL
}

# Everything of theirs, as text to compare.
people() {
    query "SELECT id, username, email, password_hash, total_watch_minutes FROM users ORDER BY id"
    query "SELECT follower_id, followed_id, created_at FROM follows ORDER BY id"
    query "SELECT user_id, title_id, status, rating, notes, episodes_watched, created_at FROM media_items ORDER BY id"
    query "SELECT media_item_id, season, episode, watched_at FROM episode_watches ORDER BY id"
    query "SELECT id, title, rating_sum, rating_count FROM titles ORDER BY id"
}

# is_as_before <what people() said>
is_as_before() {
    local now
    now="$(people)"
    [[ "$now" == "$1" ]] && return
    diff <(echo "$1") <(echo "$now") >&2
    return 1
}

revision() { query 'SELECT version_num FROM alembic_version'; }

# this_build_that_never_starts <version>: a release that changes the database as this build does, and then doesn't serve.
this_build_that_never_starts() {
    cat >"$forge/broken" <<PROGRAM
#!/bin/sh
case "\${1:-}" in
schema) $apart/new schema | sed 's/"version":"[^"]*"/"version":"$1"/' ;;
migrate) exec $apart/new migrate ;;
*) exit 1 ;;
esac
PROGRAM
    chmod 755 "$forge/broken"
    publish "$1" "$forge/broken"
}

echo "== the released program is genuine"
download_released
trust_made_up_key
sudo install -D -m 0755 "$builds/new" "$apart/new"

echo "== it runs, and people use it"
certificate
serve
install_server "$builds/trusting"
until_is 60 "$released" version
before="$(revision)"
after="$(needed "$apart/new" revision)"
[[ "$before" != "$after" ]] || { echo "this build doesn't change the database of $released" >&2; exit 1; }
add_people
people="$(people)"
[[ "$(query 'SELECT count(*) FROM users')" == 2 && "$(query 'SELECT count(*) FROM episode_watches')" == 2 ]]

echo "== a new version that changes the database and doesn't start: $released comes back, with everything"
this_build_that_never_starts 998.0.0
ends_as rolled_back 400 true
[[ "$(said failed_step)" == @(start|verify) ]]
[[ "$(version)" == "$released" ]]
[[ "$(revision)" == "$before" ]]
is_as_before "$people"
[[ -z "$(query "SELECT to_regclass('title_trackers')")" ]]
logged 'restoring the database'
# What the new version left was kept, so its changes had been made.
sudo test -f "$updates/backups/$(said kept)"

echo "== this build: the database is changed, and everything is there"
publish 999.0.0 "$builds/new"
ends_as ok 300 true
[[ "$(version)" == 999.0.0 ]]
[[ "$(revision)" == "$after" ]]
is_as_before "$people"
[[ "$(query 'SELECT trackers FROM title_trackers')" == 1 ]]
[[ "$(query 'SELECT followers, following FROM follow_counts ORDER BY user_id')" == $'0|1\n1|0' ]]
sudo renar user-list

echo "== the way back that the user guide tells is there"
[[ "$(needed /opt/renar/renar-server.old version)" == "$released" ]]
[[ "$(sudo find "$updates/backups" -name "renar-$released-*.dump" | wc -l)" == 2 ]]
echo "all is well"
