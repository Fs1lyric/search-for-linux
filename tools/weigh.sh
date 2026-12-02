#!/usr/bin/env bash
# What a run weighs: opens N tabs off-screen and prints the process tree's
# memory (tools/mem.py). Nothing reaches the live screen.
#
#   tools/weigh.sh [tabs] [binary] [url]
#
# Compare `pss` and `private` between two builds, not `rss`: most of the rss
# is WebKitGTK's own text, counted again in every process.
set -euo pipefail
cd "$(dirname "$0")/.."
tabs=${1:-4}
bin=${2:-./target/release/search}
page=${3:-about:blank}

steps="wait:3"
for _ in $(seq "$tabs"); do steps="$steps;url:$page;wait:1"; done
steps="$steps;wait:600"

export SEARCH_PROBE=${SEARCH_PROBE:-weigh}
SEARCH_OPEN="$steps" tools/headless.sh "$bin" >/tmp/weigh.log 2>&1 &
top=$!
# Xvfb, dbus and the browser need a moment; the steps above take tabs+3s.
sleep $((tabs + 12))
echo "— $bin, $tabs tabs of $page"
python3 tools/mem.py "$top"
kill -- -$top 2>/dev/null || kill $top 2>/dev/null || true
wait $top 2>/dev/null || true
