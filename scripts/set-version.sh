#!/bin/sh
# Sets the app's version everywhere it's written: tauri.conf.json (the one the
# bundle uses), app/package.json and its lock file, and the app crate's
# Cargo.toml and Cargo.lock. Usage: scripts/set-version.sh 0.2.0
set -eu
version=${1:-}
case $version in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) echo "usage: scripts/set-version.sh <major.minor.patch>" >&2; exit 1 ;;
esac
case $version in *[!0-9.]*) echo "set-version: use plain numbers, like 0.2.0 (macOS wants them)" >&2; exit 1 ;; esac

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# Only the app's own version line in each file: the first "version" key in the
# JSON files (and the root package entry in the lock file), and the one in
# Cargo.toml's [package] section.
sed -i '' -E '1,/"version":/ s/("version": *)"[^"]*"/\1"'"$version"'"/' app/src-tauri/tauri.conf.json
sed -i '' -E '1,/"version":/ s/("version": *)"[^"]*"/\1"'"$version"'"/' app/package.json
(cd app && npm install --package-lock-only --ignore-scripts --silent)
sed -i '' -E '1,/^version *=/ s/^version *= *"[^"]*"/version = "'"$version"'"/' app/src-tauri/Cargo.toml
cargo metadata --format-version 1 --offline >/dev/null

sh scripts/release.sh --check-version
git --no-pager diff --stat
