#!/bin/sh
# Builds a release of Minutely from a clean tree: the signed app, checked, in
# target/releases/Minutely-<version>.dmg, and a local tag v<version>.
# Pushing the tag is left to you. Set the version first with
# scripts/set-version.sh and commit it.
#
#   scripts/release.sh                  build, check, tag
#   scripts/release.sh --check-version  only check the version files agree
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
fail() { echo "release: $*" >&2; exit 1; }

# The version is tauri.conf.json's; every other copy must match it.
version=$(plutil -extract version raw -o - app/src-tauri/tauri.conf.json)
check_version() {
    pkg=$(plutil -extract version raw -o - app/package.json)
    lock=$(plutil -extract version raw -o - app/package-lock.json)
    crate=$(sed -n 's/^version *= *"\(.*\)"/\1/p' app/src-tauri/Cargo.toml | head -1)
    cargolock=$(grep -A1 '^name = "minutely"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
    for pair in "app/package.json:$pkg" "app/package-lock.json:$lock" \
                "app/src-tauri/Cargo.toml:$crate" "Cargo.lock:$cargolock"; do
        [ "${pair#*:}" = "$version" ] ||
            fail "${pair%%:*} has version ${pair#*:}, tauri.conf.json has $version (use scripts/set-version.sh)"
    done
}
check_version
if [ "${1:-}" = --check-version ]; then echo "version $version everywhere"; exit 0; fi
[ $# -eq 0 ] || fail "unknown option $1"

# A release is built only from committed files. Untracked files count too:
# templates/ is copied into the app whole.
[ -z "$(git status --porcelain)" ] || { git status --short >&2; fail "commit or remove these first"; }
git rev-parse -q --verify "refs/tags/v$version" >/dev/null &&
    fail "tag v$version already exists; set a new version with scripts/set-version.sh"
commit=$(git rev-parse --short HEAD)

echo "release: building Minutely $version from $commit"
(cd app && npm ci --silent && npm run tauri build -- --bundles app,dmg)

app=target/release/bundle/macos/Minutely.app
dmg=target/release/bundle/dmg/Minutely_${version}_aarch64.dmg
[ -d "$app" ] || fail "no $app"
[ -f "$dmg" ] || fail "no $dmg"

# Checks a Minutely.app: the version, every binary signed by the same team,
# arm64, linking only system libraries, the hardened runtime with the mic
# entitlement, and exactly the committed templates.
check_app() {
    a=$1
    got=$(plutil -extract CFBundleShortVersionString raw -o - "$a/Contents/Info.plist")
    [ "$got" = "$version" ] || fail "$a is version $got, not $version"
    codesign --verify --deep --strict "$a" || fail "$a: signature doesn't verify"
    team=$(codesign -dv "$a" 2>&1 | sed -n 's/^TeamIdentifier=//p')
    [ -n "$team" ] && [ "$team" != "not set" ] || fail "$a has no Team ID"
    for bin in minutely notes minutely-mcp whisper-cli whisper-server; do
        f="$a/Contents/MacOS/$bin"
        [ -x "$f" ] || fail "$bin missing from $a"
        codesign --verify --strict "$f" || fail "$bin: signature doesn't verify"
        t=$(codesign -dv "$f" 2>&1 | sed -n 's/^TeamIdentifier=//p')
        [ "$t" = "$team" ] || fail "$bin is signed by team $t, the app by $team"
        codesign -dv "$f" 2>&1 | grep -q 'flags=.*runtime' || fail "$bin isn't signed with the hardened runtime"
        [ "$(lipo -archs "$f")" = arm64 ] || fail "$bin is $(lipo -archs "$f"), not arm64"
        other=$(otool -L "$f" | tail -n +2 | awk '{print $1}' | grep -v -e '^/usr/lib/' -e '^/System/Library/' || true)
        [ -z "$other" ] || fail "$bin links libraries that won't be on a tester's Mac: $other"
    done
    codesign -d --entitlements - --xml "$a" 2>/dev/null | grep -q com.apple.security.device.audio-input ||
        fail "$a lacks the microphone entitlement"
    bundled=$(cd "$a/Contents/Resources/templates" && find . -type f | sed 's|^\./||' | sort)
    committed=$(git ls-files templates | sed 's|^templates/||' | sort)
    [ "$bundled" = "$committed" ] || fail "the bundled templates differ from the committed ones:
$(printf '%s\n' "$bundled" "---" "$committed")"
    cmp -s THIRD_PARTY.md "$a/Contents/Resources/THIRD_PARTY.txt" || fail "$a lacks the third-party credits"
}
check_app "$app"

# Check the copy inside the dmg too, since that's what the testers get.
hdiutil verify -quiet "$dmg" || fail "$dmg doesn't verify"
mnt=$(mktemp -d)
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mnt" "$dmg"
trap 'hdiutil detach -quiet "$mnt" 2>/dev/null || true; rmdir "$mnt" 2>/dev/null || true' EXIT
[ -L "$mnt/Applications" ] || fail "the dmg has no Applications link to drag the app to"
check_app "$mnt/Minutely.app"
hdiutil detach -quiet "$mnt"; rmdir "$mnt"; trap - EXIT

mkdir -p target/releases
out=target/releases/Minutely-$version.dmg
cp "$dmg" "$out"
git tag -a "v$version" -m "Minutely $version"

whisper=$(sed -n 's/^version=//p' app/scripts/build-whisper.sh)
cat <<END

Minutely $version
  dmg:     $root/$out
  size:    $(du -h "$out" | cut -f1 | tr -d ' ')
  sha256:  $(shasum -a 256 "$out" | cut -d' ' -f1)
  commit:  $commit, tagged v$version (not pushed: git push origin v$version)
  signed:  Apple Development, team $team (not notarized)
  whisper: whisper.cpp $whisper
END
