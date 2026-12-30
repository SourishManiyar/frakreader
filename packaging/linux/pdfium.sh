#!/usr/bin/env bash
# Downloads PDFium, which draws the pages, into vendor/pdfium, and compares it with the sums in
# vendor.sha256:
#
#   packaging/linux/pdfium.sh
#
# Nothing is downloaded if it is there already.
set -euo pipefail
cd "$(dirname "$0")/../.."

archive=vendor/pdfium-linux-x64.tgz
version=$(sed -n 's/^# PDFium \(chromium\/[0-9]*\).*/\1/p' vendor.sha256)
if ! sha256sum --quiet --check vendor.sha256 2>/dev/null; then
    [[ $(uname -m) == x86_64 ]] || { echo "pdfium.sh: only for 64-bit PCs" >&2; exit 1; }
    rm -rf vendor/pdfium
    mkdir -p vendor/pdfium
    # An archive that is there already is as good.
    grep " $archive\$" vendor.sha256 | sha256sum --quiet --check 2>/dev/null || curl --fail --location --silent --show-error --proto '=https' --output "$archive" \
        "https://github.com/bblanchon/pdfium-binaries/releases/download/${version/\//%2F}/pdfium-linux-x64.tgz"
    # Before it is unpacked, and then what is in it.
    grep " $archive\$" vendor.sha256 | sha256sum --quiet --check
    tar --extract --gzip --file "$archive" --directory vendor/pdfium
    sha256sum --quiet --check vendor.sha256
fi
echo "PDFium $version is in vendor/pdfium."
