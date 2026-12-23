#!/bin/bash
# Build every Linux download into dist/. Run inside an old distro (Ubuntu 22.04), so the
# program also works on every newer one:
#
#   packaging/in-container.sh packaging/build-linux.sh
#
# The .deb only gets its update source when packaging/keys/apt.gpg exists.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
name=unison-audio
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
out=dist
rm -rf "$out/work" && mkdir -p "$out/work"

# No local paths inside the program (see R1 in ENGINEERING_LOG.md).
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/build/$name"
cargo build --release --locked
bin="$target/release/$name"

share() { # everything a launcher needs, below $1/usr/share
    install -Dm644 packaging/linux/$name.desktop "$1/usr/share/applications/$name.desktop"
    install -Dm644 ui/logo.svg "$1/usr/share/icons/hicolor/scalable/apps/$name.svg"
    install -Dm644 packaging/linux/$name.png "$1/usr/share/icons/hicolor/256x256/apps/$name.png"
}

# ---- .deb
deb="$out/work/deb"
install -Dm755 "$bin" "$deb/usr/bin/$name"
share "$deb"
install -Dm644 LICENSE "$deb/usr/share/doc/$name/copyright"
mkdir -p "$deb/DEBIAN"
if [[ -s packaging/keys/apt.gpg ]]; then
    install -Dm644 packaging/keys/apt.gpg "$deb/usr/share/keyrings/$name.gpg"
    install -Dm644 packaging/linux/$name.sources "$deb/etc/apt/sources.list.d/$name.sources"
    echo "/etc/apt/sources.list.d/$name.sources" > "$deb/DEBIAN/conffiles"
else
    echo "NOTE: no packaging/keys/apt.gpg, so this .deb will not update itself" >&2
fi
cat > "$deb/DEBIAN/control" <<C
Package: $name
Version: $version
Architecture: amd64
Maintainer: lucifer046 <lucifer046@users.noreply.github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libpulse0, libfontconfig1, libxkbcommon0, libwayland-client0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon-x11-0
Recommends: pipewire-pulse | pulseaudio, pavucontrol
Section: sound
Priority: optional
Homepage: https://github.com/lucifer046/unison-audio
Description: Play your computer's sound on several outputs at once
 Mirrors the default output to any number of other devices (wired earphones,
 Bluetooth buds, speakers, a TV) and keeps them in sync.
C
dpkg-deb --root-owner-group --build "$deb" "$out/${name}_${version}_amd64.deb"

# ---- .tar.gz
tree="$out/work/tar/$name"
install -Dm755 "$bin" "$tree/$name"
install -m644 packaging/linux/{portable.txt,$name.desktop} ui/logo.svg LICENSE README.md "$tree"
tar -C "$out/work/tar" --owner=0 --group=0 -czf "$out/$name-linux-x86_64.tar.gz" "$name"

# ---- AppImage
app="$out/work/AppDir"
install -Dm755 "$bin" "$app/usr/bin/$name"
share "$app"
cp packaging/linux/$name.desktop packaging/linux/$name.png "$app"
ln -s usr/bin/$name "$app/AppRun"
tool=$(packaging/get-appimagetool.sh "$out/work")
ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream \
    --runtime-file "$out/work/runtime" "$app" "$out/$name-x86_64.AppImage"

rm -rf "$out/work"
ls -l "$out"
