#!/usr/bin/env bash
# Load real sites off-screen and report whether each one came up:
#   tools/sites.sh [OUTDIR] [url ...]
# Each site gets its own headless run, a screenshot and a log; the last line
# per site is "PROBE <url> | title | text length | element count | ready".
set -uo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-/tmp/search-sites}"
shift || true
BIN="${BIN:-target/release/search}"
mkdir -p "$OUT"
SITES=("$@")
if [ ${#SITES[@]} -eq 0 ]; then
  SITES=(
    https://www.google.com/search?q=linux
    https://www.youtube.com
    https://github.com/torvalds/linux
    https://en.wikipedia.org/wiki/Linux
    https://www.reddit.com/r/linux
    https://web.whatsapp.com
    https://discord.com/login
    https://open.spotify.com
    https://mail.google.com
    https://docs.google.com/document/u/0/
    https://www.notion.so
    https://x.com
    https://www.amazon.com
    https://chatgpt.com
    https://claude.ai
    https://www.twitch.tv
    https://www.figma.com
    https://app.slack.com
    https://outlook.live.com
    https://duckduckgo.com/?q=linux
  )
fi
PROBE='console.log("PROBE " + location.href + " | " + document.title + " | " + (document.body ? document.body.innerText.length : -1) + " | " + document.getElementsByTagName("*").length + " | " + document.readyState)'
for url in "${SITES[@]}"; do
  name=$(echo "$url" | sed -E 's#https?://##; s#[^A-Za-z0-9]+#_#g' | cut -c1-40)
  HOME_TMP=$(mktemp -d)
  mkdir -p "$HOME_TMP/config/search (test)"
  echo '{"welcomed": true}' >"$HOME_TMP/config/search (test)/settings.json"
  # A fresh profile per site, so one site's state can't hide another's bug.
  XDG_DATA_HOME="$HOME_TMP/data" XDG_CONFIG_HOME="$HOME_TMP/config" XDG_CACHE_HOME="$HOME_TMP/cache" \
  SEARCH_PROBE=1 SEARCH_OPEN="url:$url;wait:14;js:$PROBE;say:active;wait:1;shot:$OUT/$name.png;wait:1;quit" \
    timeout 60 tools/headless.sh "$BIN" >"$OUT/$name.log" 2>&1
  code=$?
  line=$(grep -a '^PROBE\|PROBE ' "$OUT/$name.log" | tail -1)
  echo "[$code] ${line:-NO PROBE  $url}"
  rm -rf "$HOME_TMP"
done
