#!/usr/bin/env bash
# Removes what install.sh has installed for the current user:
#
#   ./uninstall.sh [--prefix FOLDER]
#
# Highlights, tabs, places and settings stay. The script says where they are.
set -euo pipefail

prefix=$HOME/.local
case ${1:-} in
    "") ;;
    --prefix) prefix=$(realpath -m "${2:?--prefix needs a folder}") ;;
    *) echo "usage: ./uninstall.sh [--prefix FOLDER]" >&2; exit 1 ;;
esac

# By name, so that nothing else can be removed.
rm -f "$prefix/bin/frakreader" "$prefix/lib/frakreader/libpdfium.so" "$prefix/share/applications/frakreader.desktop"
rm -f "$prefix"/share/icons/hicolor/*/apps/frakreader.png
rm -rf "$prefix/share/licenses/frakreader"
rmdir "$prefix/lib/frakreader" 2>/dev/null || true

if command -v update-desktop-database >/dev/null && [[ -d $prefix/share/applications ]]; then
    update-desktop-database -q "$prefix/share/applications" || true
fi
icons=$prefix/share/icons/hicolor
if [[ -f $icons/icon-theme.cache ]] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -f -t "$icons" || true
fi

echo "frakreader is removed from $prefix."
saved=${XDG_DATA_HOME:-$HOME/.local/share}/frakreader
if [[ -d $saved ]]; then
    echo "Your highlights, tabs and settings are still in $saved. Delete that folder if you do not want them."
fi
