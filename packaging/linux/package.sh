#!/usr/bin/env bash
# Makes the files of a release from what packaging/linux/stage.sh has put together:
#
#   packaging/linux/package.sh STAGED RUNTIME OUT
#
# STAGED is that folder, OUT the one for the results: an AppImage, a .deb, a .tar.gz with an installer, and
# SHA256SUMS. RUNTIME is the program at the beginning of an AppImage, which opens the rest of it. It comes
# from https://github.com/AppImage/type2-runtime and has to be the one with this sum. Needs mksquashfs and
# dpkg-deb.
set -euo pipefail
usage="usage: packaging/linux/package.sh STAGED RUNTIME OUT"
staged=$(realpath "${1:?$usage}") runtime=$(realpath "${2:?$usage}") out=$(realpath -m "${3:?$usage}")
cd "$(dirname "$0")/../.."

readonly RUNTIME=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d # release 20251108
echo "$RUNTIME  $runtime" | sha256sum --quiet --check

# As people see it: 0.9, and 0.9.1 for a version that only mends errors.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
version=${version%.0}
# Everything gets the time of the last change, so that the same source gives the same files.
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}
export SOURCE_DATE_EPOCH
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
name=frakreader-$version-x86_64

# For any system: unpack it and run install.sh.
mkdir -p "$work/$name"
cp -a "$staged/." "$work/$name/"
cp packaging/linux/install.sh packaging/linux/uninstall.sh "$work/$name/"
tar --create --gzip --file "$out/$name.tar.gz" --directory "$work" --sort=name --owner=0 --group=0 \
    --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" "$name"

# For Debian, Ubuntu and what is made from them.
deb=$work/deb
mkdir -p "$deb/DEBIAN" "$deb/usr"
cp -a "$staged/." "$deb/usr/"
doc=$deb/usr/share/doc/frakreader
mkdir -p "$doc"
mv "$deb/usr/share/licenses/frakreader" "$doc/licenses"
rmdir "$deb/usr/share/licenses"
cat >"$doc/copyright" <<'END'
frakreader is licensed under MIT or Apache 2.0, as you choose. Both texts are in the folder licenses beside
this file, with those of PDFium, of the libraries in it, of the fonts and of all Rust crates in the program.
END
# What it needs from the system. It looks for most of these while it starts, so nothing else tells of them.
# Those behind "Recommends" are for the dialogs for files and printing, and for links to the internet.
cat >"$deb/DEBIAN/control" <<END
Package: frakreader
Version: $version
Architecture: amd64
Maintainer: SourishManiyar <34180172+SourishManiyar@users.noreply.github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= 2.28), libgcc-s1 | libgcc1, libdbus-1-3, libegl1, libwayland-client0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6
Recommends: libgl1-mesa-dri, xdg-desktop-portal, xdg-utils
Section: text
Priority: optional
Homepage: https://sourishmaniyar.github.io/frakreader/
Description: app for reading papers
 frakreader shows you the theorem, equation or paper behind every reference, even in PDFs without links.
END
find "$deb" -exec touch --no-dereference --date="@$SOURCE_DATE_EPOCH" {} +
find "$deb" -type d -exec chmod 755 {} +
chmod 644 "$doc/copyright"
# Older systems do not know the way of packing that is usual now.
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/frakreader_${version}_amd64.deb" >/dev/null

# One file that needs no installing.
app=$work/app
mkdir -p "$app/usr"
cp -a "$staged/." "$app/usr/"
ln -s usr/bin/frakreader "$app/AppRun"
cp packaging/linux/frakreader.desktop "$app/frakreader.desktop"
cp packaging/linux/icons/256.png "$app/frakreader.png"
ln -s frakreader.png "$app/.DirIcon"
# Zstandard, as it opens fastest. The time is that of SOURCE_DATE_EPOCH.
mksquashfs "$app" "$work/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -no-progress \
    -quiet >/dev/null
cat "$runtime" "$work/app.squashfs" >"$out/$name.AppImage"
chmod 755 "$out/$name.AppImage"

(cd "$out" && sha256sum "$name.AppImage" "frakreader_${version}_amd64.deb" "$name.tar.gz" >SHA256SUMS)
(cd "$out" && ls -l)
