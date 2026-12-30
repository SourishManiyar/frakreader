#!/usr/bin/env bash
# Tries a file of a release on this system: it is installed, started, opens a paper and writes a picture of the
# window, which is drawn without a graphics card.
#
#   packaging/linux/try.sh FILE PAPER PICTURE
#
# Needs a display, such as that of Xvfb. For systems that are thrown away afterwards: it installs for all users
# where the file is a .deb.
set -euo pipefail
usage="usage: packaging/linux/try.sh FILE PAPER PICTURE"
file=$(realpath "${1:?$usage}") paper=$(realpath "${2:?$usage}") picture=$(realpath -m "${3:?$usage}")

die() { echo "try.sh: $*" >&2; exit 1; }
unset FRAKREADER_PDFIUM
work=$(mktemp -d)
export HOME=$work/home XDG_DATA_HOME=$work/home/.local/share XDG_CONFIG_HOME=$work/home/.config
export XDG_RUNTIME_DIR=$work/run
mkdir -p "$XDG_CONFIG_HOME"
mkdir -m 700 "$XDG_RUNTIME_DIR"
case $file in
    *.AppImage)
        program=$work/frakreader.AppImage
        install -m 755 "$file" "$program"
        # Containers have no FUSE.
        [[ -e /dev/fuse ]] && command -v fusermount3 fusermount >/dev/null || export APPIMAGE_EXTRACT_AND_RUN=1
        ;;
    *.deb)
        apt-get install --yes --no-install-recommends "$file" >/dev/null
        program=/usr/bin/frakreader
        ;;
    *.tar.gz)
        tar --extract --gzip --file "$file" --directory "$work"
        "$work"/frakreader-*/install.sh
        program=$HOME/.local/bin/frakreader
        ;;
    *) die "$usage" ;;
esac
"$program" --version
export LIBGL_ALWAYS_SOFTWARE=1
timeout 120 "$program" --fresh --window 1000x1100 --movements off --theme light --reading light \
    --snapshot "$work/picture.ppm" "$paper" || die "it did not write a picture"
head -c 15 "$work/picture.ppm" | head -2
mv "$work/picture.ppm" "$picture"
rm -rf "$work"
