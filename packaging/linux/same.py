#!/usr/bin/env python3
"""Compares pictures of the window that were made on different systems:

    packaging/linux/same.py PICTURE...

All have to look like the first one. A few pixels may differ a little, as each system draws lines and letters
of the window in its own version of Mesa. Fails if one is empty or shows something else.
"""
import sys


def read(path):
    with open(path, "rb") as file:
        kind, size, most = file.readline(), file.readline(), file.readline()
        pixels = file.read()
    if kind.strip() != b"P6" or most.strip() != b"255":
        sys.exit(f"{path}: not such a picture")
    width, height = map(int, size.split())
    if len(pixels) != 3 * width * height:
        sys.exit(f"{path}: cut off")
    return (width, height), pixels


wanted, first = read(sys.argv[1])
if len(set(first[::97])) < 8:
    sys.exit(f"{sys.argv[1]}: empty")
failed = False
for path in sys.argv[2:]:
    size, pixels = read(path)
    if size != wanted:
        print(f"{path}: {size} instead of {wanted}")
        failed = True
        continue
    # Seen by eye, or only by a program.
    clear = sum(abs(a - b) > 24 for a, b in zip(first, pixels)) / len(first)
    faint = sum(a != b for a, b in zip(first, pixels)) / len(first)
    is_same = clear < 0.002
    failed |= not is_same
    print(f"{path}: {'the same' if is_same else 'DIFFERENT'}, {clear:.3%} clearly other, {faint:.3%} at all")
sys.exit(failed)
