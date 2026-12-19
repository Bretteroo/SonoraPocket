#!/usr/bin/env python3
"""Write the license texts of what a player's program is built from.

    make-licenses.py RUST_TARGET PACKAGE OUT

Every crate PACKAGE links for RUST_TARGET (build scripts' own crates left
out), with its name, version, license expression, where its source is, and
each license, copyright and notice file its published source carries; then
the fonts' licenses and those of anything else built into the program.
A crate whose source carries no such file is named with the license it
is used under, whose text (from scripts/licenses/) closes the file.
"""
import json
import subprocess
import sys
from pathlib import Path

top = Path(__file__).resolve().parent.parent
NAMES = ("license", "licence", "copying", "copyright", "notice", "unlicense", "authors")
# The standard texts, for crates that name a license and carry no file.
# Texts that name no copyright holder, kept in scripts/licenses/. A crate
# offered under several licenses is taken under the first of these it names.
COMMON = ("Apache-2.0", "MPL-2.0")


def linked(target, package):
    """The crates `package` links for `target`, by cargo's own resolution."""
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", target, "--locked"], cwd=top, check=True, capture_output=True, text=True).stdout)
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    start = next(p["id"] for p in meta["packages"] if p["name"] == package and p["id"] in meta["workspace_members"])
    seen, todo = set(), [start]
    while todo:
        here = todo.pop()
        if here in seen:
            continue
        seen.add(here)
        for dep in nodes[here]["deps"]:
            # A crate used only to build (a build script's) is not in the program.
            if any(kind["kind"] in (None, "normal") for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    members = set(meta["workspace_members"])
    return sorted((by_id[i] for i in seen if i not in members), key=lambda p: (p["name"].lower(), p["version"]))


def head_notice(source):
    """The opening block comment of a source file, when it is a license
    notice: a copyright line and the license's permission."""
    try:
        text = source.read_text(errors="replace")
    except OSError:
        return ""
    start = text.find("/*")
    if start < 0 or text[:start].strip():
        return ""
    end = text.find("*/", start)
    if end < 0:
        return ""
    lines = [line.strip().lstrip("*").strip() for line in text[start + 2:end].splitlines()]
    block = "\n".join(lines).strip()
    return block if "Copyright" in block and "Permission is hereby granted" in block else ""


def main():
    target, package, out = sys.argv[1], sys.argv[2], Path(sys.argv[3])
    parts = ["Sonora Pocket is built from the software below. Each is under its own license, given here with its copyright notices.\nSonora Pocket itself is under AGPL-3.0-only (see LICENSE); THIRD-PARTY-NOTICES.md says what each part is used for.\n"]
    bare = set()
    for crate in linked(target, package):
        folder = Path(crate["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES) and f.stat().st_size < 200_000)
        expression = crate.get("license") or "see the files below"
        head = f"{crate['name']} {crate['version']}\nLicense: {expression}\nSource: {crate.get('repository') or 'https://crates.io/crates/' + crate['name']}"
        if crate.get("authors"):
            head += "\nAuthors: " + ", ".join(crate["authors"])
        # A crate that gives its notice only at the head of its source
        # (qrcodegen's MIT notice is the opening comment of src/lib.rs).
        notice = head_notice(folder / "src/lib.rs") if not files else ""
        if notice:
            head += "\n(its published source carries no license file; its notice, from the head of src/lib.rs, follows)"
            parts.append("=" * 78 + "\n" + head + "\n")
            parts.append(f"--- src/lib.rs (opening comment) ---\n{notice}\n")
            continue
        if not files:
            taken = next((k for k in COMMON if k in expression), None)
            if taken is None:
                sys.exit(f"{crate['name']} carries no license file and names none of {COMMON}: {expression}")
            bare.add(taken)
            head += f"\n(its published source carries no license file; it is used under {taken}, whose text is at the end)"
        parts.append("=" * 78 + "\n" + head + "\n")
        for f in files:
            parts.append(f"--- {f.name} ---\n{f.read_text(errors='replace').strip()}\n")
    extra = [
        ("Roboto Flex (the interface's font)", top / "ui/assets/fonts/RobotoFlex-OFL.txt"),
        ("Noto Sans, twelve scripts (the interface's fonts)", top / "ui/assets/fonts/Noto-OFL.txt"),
    ]
    extra += [(f"{f.parent.parent.name}: {f.name}", f) for f in sorted(top.glob("devices/*/*/LICENSE-*"))]
    for title, f in extra:
        parts.append("=" * 78 + f"\n{title}\n\n{f.read_text().strip()}\n")
    for key in sorted(bare):
        f = top / "scripts/licenses" / f"{key}.txt"
        parts.append("=" * 78 + f"\n{key}, the license's text\n\n{f.read_text().strip()}\n")
    out.write_text("\n".join(parts))
    print(f"{out}: {len(parts) - 1} sections, {out.stat().st_size} bytes" + (f"; no file of their own: {sorted(bare)}" if bare else ""))


if __name__ == "__main__":
    main()
