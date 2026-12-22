#!/bin/sh
# Build Nib's two Debian packages (Debian, Ubuntu, Raspberry Pi OS):
#
#   nib       the window version; needs GTK (for the folder picker)
#   nib-term  the terminal version; needs only the C library, so it suits a
#             Pi with no desktop
#
#   make-deb.sh VERSION ARCH BINDIR OUTDIR
#
# ARCH is amd64 or arm64. BINDIR holds the release builds of nib and nib-term.
# Built on Ubuntu 22.04, so they need glibc 2.35 or later (Debian 12
# "bookworm" and Raspberry Pi OS based on it, Ubuntu 22.04 and later).
set -eu

version=$1
arch=$2
bin=$3
out=$4
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
mkdir -p "$out"

# deb versions sort "~" before anything, so 0.2.0~rc.1 comes before 0.2.0.
debversion=$(echo "$version" | sed 's/-/~/')

# make_deb NAME BINARY DEPENDS SUMMARY
make_deb() {
    name=$1
    binary=$2
    depends=$3
    summary=$4
    pkg=$(mktemp -d)
    install -Dm755 "$bin/$binary" "$pkg/usr/bin/$binary"
    install -Dm644 "$here/$name.desktop" "$pkg/usr/share/applications/$name.desktop"
    for size in 16 32 48 64 128 256 512; do
        install -Dm644 "$root/packaging/icons/nib-$size.png" \
            "$pkg/usr/share/icons/hicolor/${size}x${size}/apps/$name.png"
    done
    install -Dm644 "$root/README.md" "$pkg/usr/share/doc/$name/README.md"
    size_kb=$(du -sk "$pkg/usr" | cut -f1)
    mkdir -p "$pkg/DEBIAN"
    cat > "$pkg/DEBIAN/control" <<EOF
Package: $name
Version: $debversion
Architecture: $arch
Maintainer: Nib <nib@users.noreply.github.com>
Section: editors
Priority: optional
Homepage: https://github.com/Grozzer/nib-md
Installed-Size: $size_kb
Depends: $depends
Description: $summary
 Nib is a small, keyboard-only app for writing Markdown files in ordinary
 folders. It saves as you go, keeps recovery copies, and styles Markdown
 as you type.
EOF
    dpkg-deb --root-owner-group --build "$pkg" "$out/${name}_${debversion}_${arch}.deb"
    rm -rf "$pkg"
}

make_deb nib nib "libc6 (>= 2.35), libgtk-3-0, libxkbcommon-x11-0" \
    "Keyboard-only Markdown writing app"
make_deb nib-term nib-term "libc6 (>= 2.35)" \
    "Keyboard-only Markdown writing app for the terminal"
