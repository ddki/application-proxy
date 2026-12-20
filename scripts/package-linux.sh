#!/bin/sh
# Build and independently verify the unsigned Linux desktop package.
# Use --verify-only to re-verify the existing package without rebuilding.
set -eu

verify_only=0
output="target/linux"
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

if [ "$(uname -s)" != "Linux" ]; then
    echo "Linux package tools are required" >&2
    exit 1
fi
for tool in dpkg-deb dpkg ar sha256sum node; do
    command -v "$tool" >/dev/null 2>&1 || { echo "missing tool: $tool" >&2; exit 1; }
done

version=$(node -e 'process.stdout.write(JSON.parse(require("fs").readFileSync("package.json","utf8")).version)')
arch=$(dpkg --print-architecture)
package="$output/application-proxy_${version}_${arch}.deb"
digest="$package.sha256"
built_binary="${CARGO_TARGET_DIR:-target}/release/application-proxy"
bundle_dir="${CARGO_TARGET_DIR:-target}/release/bundle/deb"

if [ "$verify_only" -eq 0 ]; then
    pnpm exec tauri build --ci --bundles deb --no-sign --no-binary-patching
    set -- "$bundle_dir"/*.deb
    if [ "$#" -ne 1 ] || [ ! -f "$1" ]; then
        echo "expected exactly one built deb under $bundle_dir" >&2
        exit 1
    fi
    mkdir -p "$output"
    cp "$1" "$package"
fi

if [ ! -f "$package" ]; then
    echo "missing package: $package" >&2
    exit 1
fi
actual=$(sha256sum "$package" | cut -d' ' -f1)
if [ "$verify_only" -eq 1 ]; then
    [ -f "$digest" ] || { echo "missing package digest: $digest" >&2; exit 1; }
    expected=$(tr -d '[:space:]' < "$digest" | tr 'A-F' 'a-f')
    if [ "$actual" != "$expected" ]; then
        echo "deb SHA256 mismatch" >&2
        exit 1
    fi
fi

# An unsigned deb has only the control and data archives in its ar container.
members=$(ar t "$package")
echo "$members" | grep -qx 'debian-binary' || { echo "missing debian-binary" >&2; exit 1; }
echo "$members" | grep -q '^control\.tar' || { echo "missing control archive" >&2; exit 1; }
echo "$members" | grep -q '^data\.tar' || { echo "missing data archive" >&2; exit 1; }
if echo "$members" | grep -q '_gpg'; then
    echo "unexpected signature member in unsigned package" >&2
    exit 1
fi

control=$(dpkg-deb -f "$package" Package Version Architecture Depends)
echo "$control" | grep -qx 'Package: application-proxy' || { echo "unexpected package name" >&2; exit 1; }
echo "$control" | grep -qx "Version: $version" || { echo "incorrect package version" >&2; exit 1; }
echo "$control" | grep -qx "Architecture: $arch" || { echo "incorrect package architecture" >&2; exit 1; }
for dep in libayatana-appindicator3-1 libwebkit2gtk-4.1-0 libgtk-3-0; do
    echo "$control" | grep -q "$dep" || { echo "missing dependency: $dep" >&2; exit 1; }
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
dpkg-deb -x "$package" "$stage"
[ -x "$stage/usr/bin/application-proxy" ] || { echo "missing executable payload" >&2; exit 1; }
[ -f "$stage/usr/share/applications/Application Proxy.desktop" ] || { echo "missing desktop entry" >&2; exit 1; }
grep -q '^Exec=application-proxy$' "$stage/usr/share/applications/Application Proxy.desktop" ||
    { echo "unexpected desktop entry" >&2; exit 1; }
[ -f "$stage/usr/share/icons/hicolor/128x128/apps/application-proxy.png" ] ||
    { echo "missing application icon" >&2; exit 1; }
[ -f "$stage/usr/lib/Application Proxy/gstreamer-1.0/libgsttauriasset.so" ] ||
    { echo "missing bundled webview asset plugin" >&2; exit 1; }

# Every installed path must stay within the desktop package locations.
if dpkg-deb -c "$package" | awk '{$1=$2=$3=$4=$5=""; sub(/^ +/, ""); print}' |
    sed 's|^\./||' |
    grep -Ev '^$|^(usr|usr/bin|usr/bin/application-proxy|usr/share|usr/share/applications|usr/share/icons|usr/lib|usr/lib/Application Proxy)(/|$)'; then
    echo "unexpected installed path" >&2
    exit 1
fi

payload=$(sha256sum "$stage/usr/bin/application-proxy" | cut -d' ' -f1)
if [ -f "$built_binary" ]; then
    expected=$(sha256sum "$built_binary" | cut -d' ' -f1)
    if [ "$payload" != "$expected" ]; then
        echo "embedded executable differs from the tested build" >&2
        exit 1
    fi
fi

if [ "$verify_only" -eq 0 ]; then
    printf '%s\n' "$actual" > "$digest"
fi
echo "Linux desktop $version (unsigned), binary SHA256 $payload"
echo "DEB $package SHA256 $actual"
