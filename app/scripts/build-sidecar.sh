#!/bin/sh
# Builds the app's four bundled programs and copies them to where Tauri expects
# them (externalBin in tauri.conf.json, suffixed with the target triple):
# - the Swift `notes` CLI, from capture/;
# - `minutely-mcp`, the MCP server for Claude, from crates/mcp;
# - `whisper-cli` and `whisper-server`, from a pinned whisper.cpp release
#   (scripts/build-whisper.sh).
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
config=${1:-release}
triple=$(rustc -vV | sed -n 's/^host: //p')
mkdir -p "$here/src-tauri/binaries"

(cd "$here/../capture" && swift build -c "$config")
cp "$here/../capture/.build/$config/notes" "$here/src-tauri/binaries/notes-$triple"
echo "sidecar: src-tauri/binaries/notes-$triple ($config)"

if [ "$config" = release ]; then profile=--release; else profile=; fi
(cd "$here/.." && cargo build $profile -p minutely-mcp)
cp "$here/../target/$config/minutely-mcp" "$here/src-tauri/binaries/minutely-mcp-$triple"
echo "sidecar: src-tauri/binaries/minutely-mcp-$triple ($config)"

sh "$here/scripts/build-whisper.sh"
