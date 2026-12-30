#!/usr/bin/env python3
"""Prints the licenses of all Rust crates that are built into the program, for
stage.sh. It reads the copies that cargo has downloaded, and needs no network.
Texts that several crates share are printed once.
"""
import json
import subprocess
import sys
from pathlib import Path

NAMES = ("license", "licence", "copying", "notice", "copyright", "unlicense")

command = ["cargo", "metadata", "--format-version", "1", "--locked", "--offline"]
command += ["--filter-platform", "x86_64-unknown-linux-gnu"]
metadata = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
packages = {package["id"]: package for package in metadata["packages"]}
needs = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}

# What the program is made of, without what only tests or build scripts need.
waiting = [i for i, package in packages.items() if package["name"] == "frakreader"]
used = set()
while waiting:
    package = waiting.pop()
    if package in used:
        continue
    used.add(package)
    normal = [d["pkg"] for d in needs[package] if any(k["kind"] is None for k in d["dep_kinds"])]
    waiting.extend(normal)

texts, missing = {}, []
for package in sorted((packages[i] for i in used), key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue  # our own
    name = f'{package["name"]} {package["version"]} ({package["license"] or "see its license file"})'
    folder = Path(package["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(NAMES)]
    if not files:
        missing.append(f'{name}, {package["repository"]}')
    for file in files:
        text = file.read_text(errors="replace").strip()
        texts.setdefault(text, []).append(name)

print("frakreader contains these Rust crates. Each is used under one of its licenses.")
for text, names in texts.items():
    print("\n" + "=" * 80)
    print("\n".join(dict.fromkeys(names)))
    print("-" * 80 + "\n" + text)
if missing:
    print("\n" + "=" * 80 + "\nThese come without a license text of their own:")
    print("\n".join(missing))
print(f"{len(used)} crates, {len(texts)} texts, {len(missing)} without one", file=sys.stderr)
