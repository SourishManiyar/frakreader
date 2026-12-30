#!/usr/bin/env bash
# Puts everything that is installed into a folder, as it will be below /usr or ~/.local:
#
#   packaging/linux/stage.sh FOLDER
#
# Needs a release build (cargo build --release) and PDFium (packaging/linux/pdfium.sh). These are the program,
# PDFium, the entry for the menu, icons and licenses.
set -euo pipefail
folder=$(realpath -m "${1:?usage: packaging/linux/stage.sh FOLDER}")
cd "$(dirname "$0")/../.."

die() { echo "stage.sh: $*" >&2; exit 1; }
program=${CARGO_TARGET_DIR:-target}/release/frakreader
pdfium=vendor/pdfium
[[ -x $program ]] || die "$program is missing: run cargo build --release"
[[ -f $pdfium/lib/libpdfium.so ]] || die "PDFium is missing: run packaging/linux/pdfium.sh"

install -D -m 755 "$program" "$folder/bin/frakreader"
install -D -m 644 "$pdfium/lib/libpdfium.so" "$folder/lib/frakreader/libpdfium.so"
install -D -m 644 packaging/linux/frakreader.desktop "$folder/share/applications/frakreader.desktop"
for icon in packaging/linux/icons/*.png; do
    side=$(basename "$icon" .png)
    install -D -m 644 "$icon" "$folder/share/icons/hicolor/${side}x$side/apps/frakreader.png"
done
licenses=$folder/share/licenses/frakreader
rm -rf "$licenses"
install -D -m 644 -t "$licenses" LICENSE-MIT LICENSE-APACHE
install -D -m 644 crates/app/fonts/LICENSES "$licenses/fonts.txt"
install -D -m 644 "$pdfium/LICENSE" "$licenses/pdfium.txt"
install -D -m 644 -t "$licenses/pdfium" "$pdfium"/licenses/*
packaging/linux/notices.py >"$licenses/rust-crates.txt"
