#!/bin/sh
# Build and independently verify the unsigned macOS desktop package.
# Use --verify-only to re-verify the existing package without rebuilding.
set -eu

verify_only=0
output="target/macos"
while [ "$#" -gt 0 ]; do
    case "$1" in
        --verify-only) verify_only=1; shift ;;
        --package-dir)
            [ "$#" -ge 2 ] || { echo "--package-dir needs a path" >&2; exit 2; }
            output=$2
            shift 2
            ;;
        *) echo "unexpected argument: $1" >&2; exit 2 ;;
    esac
done

if [ "$(uname -s)" != "Darwin" ]; then
    echo "macOS package tools are required" >&2
    exit 1
fi
for tool in node shasum hdiutil codesign /usr/libexec/PlistBuddy; do
    command -v "$tool" >/dev/null 2>&1 || { echo "missing tool: $tool" >&2; exit 1; }
done

version=$(node -e 'process.stdout.write(JSON.parse(require("fs").readFileSync("package.json","utf8")).version)')
target=${MACOS_TARGET:-}
if [ -n "$target" ]; then
    case "$target" in
        aarch64-apple-darwin) arch=arm64 ;;
        x86_64-apple-darwin) arch=x86_64 ;;
        *) echo "unsupported macOS target: $target" >&2; exit 1 ;;
    esac
    build_dir="${CARGO_TARGET_DIR:-target}/$target/release"
else
    case "$(uname -m)" in
        arm64) arch=arm64 ;;
        x86_64) arch=x86_64 ;;
        *) echo "unsupported macOS architecture: $(uname -m)" >&2; exit 1 ;;
    esac
    build_dir="${CARGO_TARGET_DIR:-target}/release"
fi
package="$output/application-proxy_${version}_${arch}.dmg"
digest="$package.sha256"
built_binary="$build_dir/application-proxy"
bundle_dir="$build_dir/bundle/dmg"

if [ "$verify_only" -eq 0 ]; then
    if [ -n "$target" ]; then
        pnpm exec tauri build --ci --target "$target" --bundles dmg --no-sign --no-binary-patching
    else
        pnpm exec tauri build --ci --bundles dmg --no-sign --no-binary-patching
    fi
    set -- "$bundle_dir"/*.dmg
    if [ "$#" -ne 1 ] || [ ! -f "$1" ]; then
        echo "expected exactly one built dmg under $bundle_dir" >&2
        exit 1
    fi
    mkdir -p "$output"
    cp "$1" "$package"
fi

if [ ! -f "$package" ]; then
    echo "missing package: $package" >&2
    exit 1
fi
actual=$(shasum -a 256 "$package" | cut -d' ' -f1)
if [ "$verify_only" -eq 1 ]; then
    [ -f "$digest" ] || { echo "missing package digest: $digest" >&2; exit 1; }
    expected=$(tr -d '[:space:]' < "$digest" | tr 'A-F' 'a-f')
    if [ "$actual" != "$expected" ]; then
        echo "dmg SHA256 mismatch" >&2
        exit 1
    fi
fi

# Verify the disk image itself before inspecting its payload.
hdiutil verify "$package" >/dev/null 2>&1 || { echo "invalid dmg image" >&2; exit 1; }

stage=$(mktemp -d "${TMPDIR:-/tmp}/application-proxy-dmg.XXXXXX")
mount="$stage/mount"
cleanup() {
    # The mounted volume is read-only and diskimages can linger briefly; detach
    # it before removing the stage. Never let cleanup override the task result.
    if mount | grep -Fq " $mount "; then
        hdiutil detach "$mount" -force >/dev/null 2>&1 || true
    fi
    rm -rf "$stage" >/dev/null 2>&1 || true
}
trap cleanup EXIT
mkdir -p "$mount"
hdiutil attach "$package" -mountpoint "$mount" -nobrowse -noautoopen >/dev/null 2>&1 ||
    { echo "cannot mount dmg" >&2; exit 1; }

set -- "$mount"/*.app
if [ "$#" -ne 1 ] || [ ! -d "$1" ]; then
    echo "expected exactly one app bundle in dmg" >&2
    exit 1
fi
app=$1
info="$app/Contents/Info.plist"
[ -f "$info" ] || { echo "missing app Info.plist" >&2; exit 1; }
app_version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$info" 2>/dev/null) ||
    { echo "missing bundle version" >&2; exit 1; }
[ "$app_version" = "$version" ] || { echo "incorrect bundle version: $app_version" >&2; exit 1; }
executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$info" 2>/dev/null) ||
    { echo "missing bundle executable" >&2; exit 1; }
binary="$app/Contents/MacOS/$executable"
[ -x "$binary" ] || { echo "missing executable payload" >&2; exit 1; }

# The package must stay unsigned: a signed bundle would verify successfully.
if codesign --verify --deep --strict "$app" >/dev/null 2>&1; then
    echo "unexpected signed app bundle" >&2
    exit 1
fi

payload=$(shasum -a 256 "$binary" | cut -d' ' -f1)
if [ -f "$built_binary" ]; then
    expected=$(shasum -a 256 "$built_binary" | cut -d' ' -f1)
    if [ "$payload" != "$expected" ]; then
        echo "embedded executable differs from the tested build" >&2
        exit 1
    fi
fi

if [ "$verify_only" -eq 0 ]; then
    printf '%s\n' "$actual" > "$digest"
fi
echo "macOS desktop $version ($arch, unsigned), app SHA256 $payload"
echo "DMG $package SHA256 $actual"
