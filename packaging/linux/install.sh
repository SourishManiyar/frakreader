#!/usr/bin/env bash
# Installs frakreader for the current user, without root. Run it again to update.
#
#   ./install.sh [--prefix FOLDER] [--from STAGED]
#
# FOLDER is ~/.local if not given. STAGED is a folder that packaging/linux/stage.sh has made, for a build of
# your own. Without it, what is beside this file is installed. ./uninstall.sh removes it all again. What you save in the app, such as
# highlights, is in ~/.local/share/frakreader, and neither of the two touches it.
#
# frakreader is offered for opening PDF files, but the program that opens them now stays the default one.
set -euo pipefail

die() { echo "install.sh: $*" >&2; exit 1; }
from=$(dirname "$(realpath "$0")")
prefix=$HOME/.local
while (($# > 0)); do
    case $1 in
        --prefix) prefix=$(realpath -m "${2:?--prefix needs a folder}"); shift ;;
        --from) from=$(realpath -m "${2:?--from needs a folder}"); shift ;;
        *) die "usage: ./install.sh [--prefix FOLDER] [--from STAGED]" ;;
    esac
    shift
done
[[ -x $from/bin/frakreader ]] || die "$from/bin/frakreader is missing. Unpack the whole archive, or build frakreader first"
[[ $prefix != *[[:space:]\"\'\\\$\`%]* ]] || die "the folder must not have spaces, quotes or % in its name: $prefix"

# What opens PDF files now. Only the entries of this user's own folder can change that.
data=${XDG_DATA_HOME:-$HOME/.local/share}
default() { xdg-mime query default application/pdf 2>/dev/null || true; }
[[ $prefix/share == "$data" ]] && before=$(default) || before=

# Before the entry, so that the desktop finds the icon when it sees the entry. A program that runs now
# keeps its old files.
licenses=share/licenses/frakreader
rm -rf "${prefix:?}/$licenses"
(cd "$from" && find lib share bin -type f ! -name '*.desktop' -print0) | while IFS= read -r -d '' file; do
    mode=644
    [[ $file != bin/* ]] || mode=755
    install -D -m "$mode" "$from/$file" "$prefix/$file"
done
# A running desktop looks for new icons only if the time of this folder has changed.
touch "$prefix/share/icons/hicolor"

# With the full path, because the desktop may not look into ~/.local/bin.
entry=share/applications/frakreader.desktop
install -D -m 644 "$from/$entry" "$prefix/$entry"
sed -i "s|^Exec=frakreader|Exec=$prefix/bin/frakreader|; s|^TryExec=frakreader|TryExec=$prefix/bin/frakreader|" "$prefix/$entry"

# So that the desktop notices the new entry and icons at once.
command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || true
icons=$prefix/share/icons/hicolor
if [[ -f $icons/icon-theme.cache ]] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -f -t "$icons" || true
fi

if [[ -n $before && $before != frakreader.desktop && $(default) == frakreader.desktop ]]; then
    # Nothing was chosen explicitly, and the newest entry would have won.
    xdg-mime default "$before" application/pdf
    echo "PDF files are still opened by ${before%.desktop}."
fi

size=$(du -ch "$prefix/bin/frakreader" "$prefix/lib/frakreader" "$prefix/$licenses" | tail -1 | cut -f1)
echo "$("$prefix/bin/frakreader" --version) is installed in $prefix ($size)."
case :$PATH: in
    *:"$prefix/bin":*) ;;
    *) echo "To start it as frakreader in a terminal, add $prefix/bin to your PATH." ;;
esac
