#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/26 20:01:22.925414
#+ Revised: 	2026/12/26 20:38:16.704009
# ------------------------------------------------------------------------------

# Builds the Rust server's program for Linux on a Windows PC, for a release (docs/development.md, "Releases and their
# signature"):
#
#   scripts/build_linux.sh [commit]     HEAD when none is named; what isn't committed is left out
#
# It is built inside a WSL distribution as old as the oldest system it must run on, because a program needs the glibc
# it was linked with or a newer one. That distribution needs no network: the crates are fetched here and go in with the
# sources. It leaves dist/renar-server-<version>-linux-x86_64 and its .b3, and signs nothing.
#
# Settings, from the environment:
#   LINUX_BUILD_DISTRO   the WSL distribution (default Ubuntu-20.04), which needs gcc and binutils
#   LINUX_BUILD_RUST     the folder there with Rust's bin/, from its home or from / (default rust195)
#   LINUX_BUILD_JOBS     how many compilers at once (default 4)
set -euo pipefail

newest_glibc=2.31

fail() {
    echo "build_linux: $*" >&2
    exit 1
}

# The part inside WSL: inside <folder with sources.tar> <the compiler's folder> <jobs>
inside() {
    local shared="$1" rust="$2" jobs="$3" program needed
    [[ "$rust" == /* ]] || rust="$HOME/$rust"
    [[ -x "$rust/bin/cargo" ]] || fail "there is no $rust/bin/cargo: set LINUX_BUILD_RUST"
    build="$(mktemp -d "${TMPDIR:-/tmp}/renar-build.XXXXXX")"
    trap 'rm -rf "$build"' EXIT
    tar -xf "$shared/sources.tar" -C "$build"
    mkdir "$build/home"
    cat >"$build/home/config.toml" <<TOML
[source.crates-io]
replace-with = "vendored-sources"
[source.vendored-sources]
directory = "$build/vendor"
TOML
    # The program names its source files in a panic: from this folder on, not where it was on this computer.
    (cd "$build/src/rust" && PATH="$rust/bin:$PATH" CARGO_HOME="$build/home" CARGO_TARGET_DIR="$build/target" \
        RUSTFLAGS="--remap-path-prefix=$build=." \
        nice -n 10 cargo build --release --locked --offline --jobs "$jobs" --bin renar-server)
    program="$build/target/release/renar-server"
    needed="$(objdump -T "$program" | { grep -o 'GLIBC_[0-9][0-9.]*' || true; } | sort -Vu | tail -n 1)"
    [[ -n "$needed" ]] || fail "the program names no version of glibc"
    echo "newest glibc symbol: $needed"
    [[ "$(printf '%s\n' "$needed" "GLIBC_$newest_glibc" | sort -V | tail -n 1)" == "GLIBC_$newest_glibc" ]] ||
        fail "it needs $needed, newer than $newest_glibc: build it in an older distribution"
    cp "$program" "$shared/renar-server"
}

in_wsl() { # without Git Bash rewriting the paths, and without a shell there reading the words again
    MSYS_NO_PATHCONV=1 wsl.exe -d "${LINUX_BUILD_DISTRO:-Ubuntu-20.04}" --exec "$@" </dev/null
}

outside() {
    local script commit version name there
    script="$(realpath "${BASH_SOURCE[0]}")"
    cd "$(dirname "$script")/.."
    commit="$(git rev-parse --verify --quiet "$1^{commit}")" || fail "there is no commit $1"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    mkdir "$work/src"
    # As they are in the repository: on Windows git would write other line ends.
    git -c core.autocrlf=false archive "$commit" | tar -xf - -C "$work/src"
    version="$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' "$work/src/pyproject.toml")"
    [[ "$version" =~ ^[0-9.]+$ ]] || fail "pyproject.toml of $1 has no version"
    name="renar-server-$version-linux-x86_64"
    echo "building $name from $commit"
    (cd "$work/src/rust" && cargo vendor --quiet --locked ../../vendor >/dev/null)
    # One file, because WSL reads thousands of small ones from a Windows disk very slowly.
    tar -cf "$work/sources.tar" -C "$work" src vendor
    cp "$script" "$work/build_linux.sh"
    there="$(in_wsl wslpath -a "$(cygpath -m "$work")")"
    in_wsl bash "$there/build_linux.sh" --inside "$there" "${LINUX_BUILD_RUST:-rust195}" "${LINUX_BUILD_JOBS:-4}"
    mkdir -p dist
    mv "$work/renar-server" "dist/$name"
    (cd dist && b3sum "$name" >"$name.b3" && cat "$name.b3")
}

if [[ "${1:-}" == --inside ]]; then
    shift
    inside "$@"
else
    (($# <= 1)) || fail "usage: scripts/build_linux.sh [commit]"
    outside "${1:-HEAD}"
fi
