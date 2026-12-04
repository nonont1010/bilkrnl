#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate docs/docs-manifest.json: every tracked Markdown file the GitHub Pages docs hub
(docs/docs.html) lists and the viewer (docs/view.html) renders.

Source of truth is `git ls-files '*.md'`, so new docs appear after one regeneration and
`--check` (run by scripts/verify.sh --quick) fails if the committed manifest is stale.
Hidden internal trees (.planning/, .superpowers/, ...) are excluded.

  scripts/gen-docs-manifest.py           write docs/docs-manifest.json
  scripts/gen-docs-manifest.py --check   exit 1 if it is out of date
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "docs-manifest.json")
REPO = "nonont1010/bilkrnl"
BRANCH = "main"


def title_of(path):
    # Read the staged/committed blob (git index), not the working tree, so local uncommitted
    # edits cannot make --check disagree between machines.
    text = subprocess.check_output(["git", "show", ":" + path], cwd=ROOT).decode("utf-8", "replace")
    fence = False
    for line in text.splitlines(True):
        if line.lstrip().startswith(("```", "~~~")):
            fence = not fence
        elif not fence and re.match(r"#\s+\S", line):
            t = re.sub(r"[`*_]", "", line[1:].strip())
            return re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", t)
    return os.path.basename(path)


def group_of(path):
    parts = path.split("/")
    if len(parts) == 1:
        return "Repository"
    if parts[0] == "docs":
        return "docs" if len(parts) == 2 else "docs/" + parts[1]
    return parts[0]


def build():
    files = subprocess.check_output(["git", "ls-files", "*.md"], cwd=ROOT, text=True).split()
    docs = []
    for p in sorted(files):
        if any(seg.startswith(".") for seg in p.split("/")):
            continue
        docs.append({"path": p, "title": title_of(p), "group": group_of(p)})
    return json.dumps({"repo": REPO, "branch": BRANCH, "docs": docs}, indent=1, ensure_ascii=False) + "\n"


def main():
    want = build()
    if "--check" in sys.argv[1:]:
        have = open(OUT, encoding="utf-8").read() if os.path.exists(OUT) else ""
        if have != want:
            print("docs/docs-manifest.json is stale; run scripts/gen-docs-manifest.py", file=sys.stderr)
            return 1
        return 0
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(want)
    print("docs-manifest: %d documents -> %s" % (want.count('"path"'), os.path.relpath(OUT, ROOT)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
