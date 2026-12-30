#!/usr/bin/env bash
# Says which glibc a program or library needs, and fails if that is newer than the oldest system that we
# promise:
#
#   packaging/linux/glibc.sh FILE...
set -euo pipefail
readonly NEWEST=2.28 # Debian 10, Ubuntu 18.10, RHEL 8

(($# > 0)) || { echo "usage: packaging/linux/glibc.sh FILE..." >&2; exit 2; }
failed=0
for file in "$@"; do
    all=$(objdump --dynamic-syms "$file")
    # Without any there is something wrong with the file, or with this script.
    needed=$(grep -o 'GLIBC_[0-9.]*' <<<"$all" | cut -d_ -f2 | sort -Vu | tail -1)
    [[ -n $needed ]] || { echo "$file: no version found" >&2; exit 1; }
    echo "$file needs glibc $needed and $(objdump --private-headers "$file" | awk '/NEEDED/ { printf "%s ", $2 }')"
    if [[ $(printf '%s\n' "$needed" $NEWEST | sort -V | tail -1) != "$NEWEST" ]]; then
        echo "$file: newer than $NEWEST, because of:" >&2
        grep "GLIBC_$needed" <<<"$all" >&2
        failed=1
    fi
done
exit $failed
