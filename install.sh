#!/usr/bin/env bash
# Builds Search in release and installs it for this user: the binary, a
# launcher that finds WebKitGTK 6 (system, else ~/.local/opt/webkitgtk-6.0),
# the icon and the desktop entry.
set -euo pipefail
cd "$(dirname "$0")"
source ./dev-env.sh
cargo build --release
install -Dm755 target/release/search "$HOME/.local/lib/search-for-linux/search"
cat > "$HOME/.local/bin/search-for-linux" <<'LAUNCH'
#!/usr/bin/env bash
if ! ldconfig -p 2>/dev/null | grep -q libwebkitgtk-6.0.so.4; then
  export LD_LIBRARY_PATH="$HOME/.local/opt/webkitgtk-6.0/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$HOME/.local/lib/search-for-linux/search" "$@"
LAUNCH
chmod +x "$HOME/.local/bin/search-for-linux"
install -Dm644 packaging/search.svg "$HOME/.local/share/icons/hicolor/scalable/apps/app.searchbrowser.Search.svg"
install -Dm644 packaging/app.searchbrowser.Search.desktop "$HOME/.local/share/applications/app.searchbrowser.Search.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "Installed: search-for-linux"
