#!/bin/sh
# Builds the Swift `notes` CLI and copies it to where Tauri expects the sidecar
# (externalBin "binaries/notes" in tauri.conf.json, suffixed with the target triple).
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
config=${1:-release}
(cd "$here/../capture" && swift build -c "$config")
triple=$(rustc -vV | sed -n 's/^host: //p')
mkdir -p "$here/src-tauri/binaries"
cp "$here/../capture/.build/$config/notes" "$here/src-tauri/binaries/notes-$triple"
echo "sidecar: src-tauri/binaries/notes-$triple ($config)"
