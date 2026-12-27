#!/bin/sh
# Builds Paw for Linux and packs it: a .deb (Tauri's bundler; it depends on
# bubblewrap, which the sandbox uses) and a .tar.gz with the binary, its icon
# and a .desktop file. Run on Linux (the release workflow, or build.sh in a
# container): Tauri can't build Linux apps from macOS.
#   package.sh [out-dir]       (default: paw/src-tauri/target/linux-dist)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
paw=$(cd "$here/../.." && pwd)
out=${1:-$paw/src-tauri/target/linux-dist}
target=${CARGO_TARGET_DIR:-$paw/src-tauri/target}
version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$paw/src-tauri/tauri.conf.json")
arch=$(uname -m)

cd "$paw"
tauri build --bundles deb
mkdir -p "$out"
cp "$target"/release/bundle/deb/*.deb "$out/"

# The tarball: paw/ with the binary, the icon and a .desktop file.
stage=$(mktemp -d)
mkdir "$stage/paw"
cp "$target/release/paw" "$stage/paw/paw"
cp "$paw/src-tauri/icons/128x128@2x.png" "$stage/paw/paw.png"
cp "$paw/../LICENSE" "$paw/../NOTICE" "$stage/paw/"
cat > "$stage/paw/paw.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Paw
Comment=Agentic terminal multiplexer
Exec=paw
Icon=paw
Terminal=false
Categories=Development;
StartupWMClass=paw
DESKTOP
cat > "$stage/paw/README" <<README
Paw $version for Linux ($arch)

Put paw somewhere on your PATH (say ~/.local/bin), and for a launcher entry
copy paw.desktop to ~/.local/share/applications and paw.png to
~/.local/share/icons/hicolor/256x256/apps/paw.png.

Paw needs WebKitGTK 4.1 (libwebkit2gtk-4.1-0), and its sandbox needs
bubblewrap (sudo apt install bubblewrap). The .deb brings both along.
README
desktop-file-validate "$stage/paw/paw.desktop" 2>/dev/null || true
tar -C "$stage" -czf "$out/Paw_${version}_linux_${arch}.tar.gz" paw
rm -rf "$stage"
ls -la "$out"
