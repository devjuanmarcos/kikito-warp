#!/usr/bin/env bash
# Runs cargo with everything temporary inside this checkout, one job and low priority.
#   ./script/windows/cargo_local.sh test -p kikito_copies
# CARGO_BUILD_JOBS=4 asks for more cores.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

temporary="$PWD/target/temp/$$"
mkdir -p "$temporary"
trap 'rm -rf "$temporary"' EXIT

if command -v cygpath >/dev/null; then
    temporary_native="$(cygpath -w "$temporary")"
    ceiling="$(cygpath -m "$PWD/target/temp")"
else
    temporary_native="$temporary"
    ceiling="$PWD/target/temp"
fi

# Tests that create repositories must not find the one of this checkout above their folders.
export GIT_CEILING_DIRECTORIES="$ceiling"
export TMP="$temporary_native" TEMP="$temporary_native" TMPDIR="$temporary_native"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}" CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
nice -n 19 cargo "$@"
