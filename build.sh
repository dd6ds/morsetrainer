#!/bin/sh
# Baut MorseTrainer als Release und legt fertige Pakete in dist/ ab.
#
#   ./build.sh                  alles, was auf diesem System möglich ist
#   ./build.sh linux windows    nur die genannten Ziele
#
# Ziele und wo sie gebaut werden können:
#   linux     auf Linux          (braucht pkg-config und die ALSA-Header)
#   windows   auf jedem System   (braucht rustup und mingw-w64)
#   freebsd   auf FreeBSD        (pkg install rust alsa-lib pkgconf)
#   macos     auf macOS          (Universal-Binary Intel + Apple Silicon)
#
# FreeBSD und macOS brauchen Systembibliotheken bzw. das Apple-SDK und werden
# deshalb nicht von Linux aus gebaut. Der GitHub-Workflow baut alle vier.
set -eu

cd "$(dirname "$0")"

APP=morsetrainer
VERSION=$(sed -n 's/^version *= *"\(.*\)".*/\1/p' Cargo.toml | head -n 1)
TARGET_DIR=${CARGO_TARGET_DIR:-target}
DIST=dist
HOST=$(uname -s)

info() { printf '\n==> %s\n' "$*"; }
die() { printf 'Fehler: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

usage() { sed -n '2,/^set -eu/{/^#/s/^# \{0,1\}//p;}' "$0"; }

# Stellt sicher, dass die Standardbibliothek für ein Ziel installiert ist.
need_target() {
    libdir=$(rustc --print target-libdir --target "$1" 2>/dev/null) || libdir=
    if [ -n "$libdir" ] && [ -d "$libdir" ]; then return 0; fi
    have rustup || die "Rust-Ziel $1 fehlt; dafür wird rustup benötigt (https://rustup.rs)."
    rustup target add "$1"
}

need_alsa() {
    have pkg-config || die "pkg-config fehlt. $1"
    pkg-config --exists alsa || die "ALSA-Header fehlen. $1"
}

# package <binary> <paketname> <tar|zip>
package() {
    stage="$DIST/$2"
    rm -rf "$stage" "$stage.tar.gz" "$stage.zip"
    mkdir -p "$stage"
    cp "$1" "$stage/"
    for f in README.md LICENSE; do
        if [ -f "$f" ]; then cp "$f" "$stage/"; fi
    done
    if [ "$3" = zip ] && have zip; then
        (cd "$DIST" && zip -qr "$2.zip" "$2")
        out="$stage.zip"
    else
        tar -czf "$stage.tar.gz" -C "$DIST" "$2"
        out="$stage.tar.gz"
    fi
    rm -rf "$stage"
    info "Fertig: $out"
}

build_linux() {
    [ "$HOST" = Linux ] || die "Das Linux-Paket muss auf Linux gebaut werden."
    need_alsa "Debian/Ubuntu: apt install pkg-config libasound2-dev; Fedora/Rocky: dnf install pkgconf-pkg-config alsa-lib-devel"
    cargo build --release --locked
    package "$TARGET_DIR/release/$APP" "$APP-$VERSION-linux-$(uname -m)" tar
}

build_windows() {
    t=x86_64-pc-windows-gnu
    have x86_64-w64-mingw32-gcc ||
        die "mingw-w64 fehlt. Debian/Ubuntu: apt install gcc-mingw-w64-x86-64; Fedora: dnf install mingw64-gcc; macOS: brew install mingw-w64"
    need_target "$t"
    cargo build --release --locked --target "$t"
    package "$TARGET_DIR/$t/release/$APP.exe" "$APP-$VERSION-windows-x86_64" zip
}

build_freebsd() {
    [ "$HOST" = FreeBSD ] || die "Das FreeBSD-Paket muss auf FreeBSD gebaut werden (oder per GitHub-Workflow)."
    need_alsa "pkg install alsa-lib pkgconf"
    cargo build --release --locked
    package "$TARGET_DIR/release/$APP" "$APP-$VERSION-freebsd-$(uname -m)" tar
}

build_macos() {
    [ "$HOST" = Darwin ] || die "Das macOS-Paket muss auf macOS gebaut werden (oder per GitHub-Workflow)."
    export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
    for t in x86_64-apple-darwin aarch64-apple-darwin; do
        need_target "$t"
        cargo build --release --locked --target "$t"
    done
    mkdir -p "$TARGET_DIR/universal"
    lipo -create -output "$TARGET_DIR/universal/$APP" \
        "$TARGET_DIR/x86_64-apple-darwin/release/$APP" \
        "$TARGET_DIR/aarch64-apple-darwin/release/$APP"
    package "$TARGET_DIR/universal/$APP" "$APP-$VERSION-macos-universal" tar
}

case "${1:-}" in
    -h | --help | help) usage; exit 0 ;;
esac

have cargo || die "cargo nicht gefunden. Rust installieren: https://rustup.rs"
[ -n "$VERSION" ] || die "Version in Cargo.toml nicht gefunden."

if [ $# -eq 0 ] || [ "$1" = all ]; then
    case "$HOST" in
        Linux) set -- linux ;;
        FreeBSD) set -- freebsd ;;
        Darwin) set -- macos ;;
        *) set -- ;;
    esac
    if have x86_64-w64-mingw32-gcc; then
        set -- "$@" windows
    else
        info "Windows wird übersprungen: mingw-w64 ist nicht installiert."
    fi
    [ $# -gt 0 ] || die "Auf $HOST ist kein Ziel baubar."
    info "Baue auf $HOST: $*  (alle vier Plattformen: GitHub-Workflow)"
fi

for goal in "$@"; do
    case "$goal" in
        linux | windows | freebsd | macos) ;;
        *) die "Unbekanntes Ziel: $goal (linux, windows, freebsd, macos)" ;;
    esac
done

mkdir -p "$DIST"
for goal in "$@"; do
    info "$APP $VERSION: $goal"
    "build_$goal"
done
