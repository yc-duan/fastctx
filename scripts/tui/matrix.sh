#!/bin/bash
# Plays the matrix screens (screens/m0-zh.txt, m0-en.txt: every place and a
# page under most, nothing changed) across looks, sizes and languages with
# drive.sh, then checks every screen with lint_cells.py. Layout depends on
# size and language, colour on theme and depth: one look takes every size
# and language, the others two each.
#   matrix.sh [out-dir]
here=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "${1:-matrix-out}")
rm -rf "$out"
mkdir -p "$out"
play() {
  local name=$1 size=$2 lang=$3
  shift 3
  bash "$here/drive.sh" "$here/screens/m0-$lang.txt" "$out/$name-$size-$lang" "$size" "$lang" "$@" \
    > "$out/$name-$size-$lang.log" 2>&1
  echo "$name $size $lang: exit $?" >> "$out/summary.txt"
}
for size in 170x44 120x40 96x30 80x24; do
  for lang in zh en; do play warm-black-truecolor "$size" "$lang" warm-black truecolor; done
done
for look in "ink-black truecolor" "warm-white truecolor" "warm-black 256" "warm-white 256" "warm-black ansi16" "warm-black mono"; do
  set -- $look
  play "$1-$2" 120x40 zh "$1" "$2"
  play "$1-$2" 80x24 en "$1" "$2"
done
python "$here/lint_cells.py" "$out" --quiet > "$out/lint.txt" 2>&1
tail -n 1 "$out/lint.txt" >> "$out/summary.txt"
cat "$out/summary.txt"
