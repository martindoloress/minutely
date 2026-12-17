#!/bin/sh
# Builds whisper.cpp's `whisper-cli` and `whisper-server` from a pinned release
# and copies them to src-tauri/binaries/whisper-{cli,server}-<triple>, the app's
# third and fourth sidecars (whisper-server is dictation's, milestone 7).
#
# They're statically linked (no libwhisper or libggml dylibs) with the Metal
# shaders compiled in, so the app needs nothing from Homebrew. The source is
# downloaded into app/build/ (ignored by git), checked against a pinned SHA-256
# and built with CMake (`brew install cmake`). Skips everything when the copy
# for the pinned version is already there.
set -eu

version=1.9.6
sha256=7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445

here=$(cd "$(dirname "$0")/.." && pwd)
triple=$(rustc -vV | sed -n 's/^host: //p')
bins="$here/src-tauri/binaries"
stamp="$here/build/whisper-cli-$triple.version"

if [ -x "$bins/whisper-cli-$triple" ] && [ -x "$bins/whisper-server-$triple" ] \
    && [ "$(cat "$stamp" 2>/dev/null)" = "$version" ]; then
    echo "sidecar: whisper-cli and whisper-server (whisper.cpp $version, already built)"
    exit 0
fi

command -v cmake >/dev/null || { echo "build-whisper: cmake not found (brew install cmake)" >&2; exit 1; }

build="$here/build"
src="$build/whisper.cpp-$version"
tarball="$build/whisper.cpp-$version.tar.gz"
mkdir -p "$build" "$here/src-tauri/binaries"

if [ ! -d "$src" ]; then
    curl -fsSL -o "$tarball.part" "https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v$version.tar.gz"
    got=$(shasum -a 256 "$tarball.part" | cut -d' ' -f1)
    if [ "$got" != "$sha256" ]; then
        rm -f "$tarball.part"
        echo "build-whisper: checksum mismatch for v$version (got $got)" >&2
        exit 1
    fi
    mv "$tarball.part" "$tarball"
    tar -xzf "$tarball" -C "$build"
    rm -f "$tarball"
fi

cmake -S "$src" -B "$src/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_OSX_DEPLOYMENT_TARGET=14.4 \
    -DBUILD_SHARED_LIBS=OFF \
    -DGGML_METAL=ON \
    -DGGML_METAL_EMBED_LIBRARY=ON \
    -DGGML_NATIVE=OFF \
    -DGGML_BLAS=ON \
    -DWHISPER_BUILD_EXAMPLES=ON \
    -DWHISPER_BUILD_TESTS=OFF \
    -DWHISPER_BUILD_SERVER=ON \
    -DWHISPER_SDL2=OFF \
    -DWHISPER_CURL=OFF
cmake --build "$src/build" --config Release --target whisper-cli whisper-server -j "$(sysctl -n hw.ncpu)"

for bin in whisper-cli whisper-server; do
    cp "$src/build/bin/$bin" "$bins/$bin-$triple"
    echo "sidecar: src-tauri/binaries/$bin-$triple (whisper.cpp $version)"
done
echo "$version" > "$stamp"
