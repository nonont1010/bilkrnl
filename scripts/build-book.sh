#!/usr/bin/env bash
# Render docs/book/*.md to docs/book/dist/: combined pandoc Markdown, HTML,
# LaTeX and PDF. Needs cargo, pandoc, xelatex, Chrome (or Chromium)
# and the DejaVu fonts.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
BOOK=docs/book
CHROME="${CHROME:-$(command -v google-chrome || command -v chromium)}"
DIST=$BOOK/dist

# The computed appendices must match what the interpreters produce today.
CARGO_TARGET_DIR=target/book-gen \
  cargo run -q --manifest-path tools/book-gen/Cargo.toml -- . --check

mkdir -p "$DIST/figures"
COMBINED=$DIST/bilkrnl-book.md
: > "$COMBINED"
CHAPTERS=("$BOOK"/[0-9][0-9]-*.md
  "$BOOK"/appendix-a-*.md "$BOOK"/appendix-b-*.md "$BOOK"/generated-job-ledger.md
  "$BOOK"/appendix-d-*.md "$BOOK"/generated-job-listings.md
  "$BOOK"/generated-source-excerpts.md "$BOOK"/appendix-g-*.md
  "$BOOK"/generated-worked-example.md)
for f in "${CHAPTERS[@]}"; do
  base=$(basename "$f")
  if [[ $base == 00-* ]]; then
    sed '1s/^# .*/# Chapter 0. Background and Purpose/' "$f" >> "$COMBINED"
  elif [[ $base =~ ^([0-9][0-9])- ]]; then
    sed "1s/^# /# Chapter $((10#${BASH_REMATCH[1]})). /" "$f" >> "$COMBINED"
  else
    cat "$f" >> "$COMBINED"
  fi
  printf '\n\n' >> "$COMBINED"
done

grep -ohE '\.\./assets/examples/[A-Za-z0-9_-]+\.svg' "$COMBINED" | sort -u |
  while read -r rel; do
    name=$(basename "$rel" .svg)
    # Headless Chrome, not inkscape: inkscape drops most of these figures.
    read -r w h < <(grep -m1 -o 'viewBox="[^"]*"' "$BOOK/$rel" |
      awk -F'[ "]' '{printf "%d %d\n", $(NF-2), $(NF-1)}')
    "$CHROME" --headless=new --disable-gpu --hide-scrollbars \
      --force-device-scale-factor=2 --window-size="$w,$h" \
      --screenshot="$ROOT/$DIST/figures/$name.png" \
      "file://$ROOT/docs/assets/examples/$name.svg" >/dev/null 2>&1
    [[ -s $DIST/figures/$name.png ]] || { echo "figure failed: $rel" >&2; exit 1; }
  done

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct -- "$BOOK" 2>/dev/null || date +%s)}"
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(date +%s)}
COMMON=(--from=gfm+tex_math_dollars-tex_math_dollars --toc --toc-depth=2
        --lua-filter=scripts/book-filter.lua
        --metadata=title:"bilkrnl and Crucible"
        --metadata=subtitle:"Execution without inherited trust"
        --metadata=lang:en)

pandoc "${COMMON[@]}" --standalone --embed-resources --resource-path="$BOOK" \
  --metadata=pagetitle:"bilkrnl and Crucible" -o "$DIST/bilkrnl-book.html" "$COMBINED"

pandoc "${COMMON[@]}" --standalone --to=latex --top-level-division=chapter \
  --include-in-header=scripts/book-header.tex \
  -V documentclass=report -V papersize=letter -V fontsize=11pt \
  -V geometry:margin=1in -V mainfont="DejaVu Serif" \
  -V sansfont="DejaVu Sans" -V monofont="DejaVu Sans Mono" \
  -V colorlinks=true -o "$DIST/bilkrnl-book.tex" "$COMBINED"

# Three passes settle the table of contents. Aux files stay out of the tree.
AUX=target/book-aux
mkdir -p "$AUX"
for _ in 1 2 3; do
  (cd "$DIST" && xelatex -interaction=nonstopmode -halt-on-error \
     -output-directory="$ROOT/$AUX" bilkrnl-book.tex >/dev/null) ||
    { tail -30 "$AUX/bilkrnl-book.log" >&2; exit 1; }
done
cp "$AUX/bilkrnl-book.pdf" "$DIST/bilkrnl-book.pdf"

if grep -q "Missing character" "$AUX/bilkrnl-book.log"; then
  grep "Missing character" "$AUX/bilkrnl-book.log" | sort -u | head >&2
  echo "book: the fonts lack some characters" >&2
  exit 1
fi
echo "book: $(grep -oE 'Output written on .*\([0-9]+ pages' "$AUX/bilkrnl-book.log" |
  grep -oE '[0-9]+ pages') -> $DIST"
