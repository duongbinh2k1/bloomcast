#!/bin/sh
# Runs every fuzz target in parallel for SECONDS (default 3600) inside the
# fuzz image. From the repository root:
#   podman build -t bloomcast-fuzz -f docker/fuzz.Dockerfile docker
#   podman run --rm -v "$PWD":/src -v bloomcast-fuzz-target:/target bloomcast-fuzz sh docker/fuzz.sh 3600
# (`docker` works the same.) Exit status is non-zero if any target crashed.
set -u
# The repository's rust-toolchain.toml pins a stable release; fuzzing needs nightly.
export RUSTUP_TOOLCHAIN=nightly
SECONDS_TO_RUN="${1:-3600}"
# Six targets share the VM's memory.
FLAGS="-max_total_time=$SECONDS_TO_RUN -rss_limit_mb=1280 -timeout=10 -print_final_stats=1"

seed() {
  mkdir -p "$1"
  shift
  for file in "$@"; do
    [ -f "$file" ] && cp "$file" "$1/seed-$(echo "$file" | tr '/' '_')" 2>/dev/null
  done
  return 0
}

seed crates/ooxml/fuzz/corpus/read_package fixtures/*/template.docx fixtures/*/expected.docx
seed crates/core/fuzz/corpus/normalize_part fixtures/*/src/*.xml
seed crates/typst/fuzz/corpus/metafile_svg crates/typst/fuzz/seeds/*
seed crates/core/fuzz/corpus/render_rich_text fixtures/rich-text/data.json
seed crates/core/fuzz/corpus/render_spreadsheet fixtures/*/src/package/xl/worksheets/*.xml
mkdir -p crates/core/fuzz/corpus/parse_tag
grep -ohE '\{\{[^}]{1,120}\}\}' docs/04-template-syntax.md | sed 's/^{{//; s/}}$//' | sort -u | \
  awk '{ f = sprintf("crates/core/fuzz/corpus/parse_tag/seed-%04d", NR); printf "%s", $0 > f; close(f) }'

run() {
  crate="$1"; target="$2"
  ( cd "crates/$crate/fuzz" && CARGO_TARGET_DIR="/target/$crate" \
      cargo fuzz run --sanitizer address "$target" -- $FLAGS ) > "/target/$target.log" 2>&1
  status=$?
  echo "$target: exit $status"
  tail -n 12 "/target/$target.log"
  return $status
}

# Build one at a time first: parallel first runs race on rustup and cargo.
for pair in ooxml:read_package core:parse_tag core:normalize_part core:render_rich_text core:render_spreadsheet typst:metafile_svg; do
  crate="${pair%%:*}"; target="${pair#*:}"
  ( cd "crates/$crate/fuzz" && CARGO_TARGET_DIR="/target/$crate" \
      cargo fuzz build --sanitizer address "$target" ) || exit 1
done

run ooxml read_package & a=$!
run core parse_tag & b=$!
run core normalize_part & c=$!
run typst metafile_svg & d=$!
run core render_rich_text & e=$!
run core render_spreadsheet & f=$!
failed=0
wait $a || failed=1
wait $b || failed=1
wait $c || failed=1
wait $d || failed=1
wait $e || failed=1
wait $f || failed=1
exit $failed
