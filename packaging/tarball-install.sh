#!/usr/bin/env bash
# Installs the prebuilt Search in this tarball for this user: the binary, a
# launcher that finds WebKitGTK 6 (system, else ~/.local/opt/webkitgtk-6.0),
# the icon and the desktop entry. No toolchain, no build.
set -euo pipefail
cd "$(dirname "$0")"

if ! pkg-config --exists webkitgtk-6.0 2>/dev/null \
   && ! ldconfig -p 2>/dev/null | grep -q libwebkitgtk-6.0.so \
   && [ ! -d "$HOME/.local/opt/webkitgtk-6.0" ]; then
  echo "warning: WebKitGTK 6.0 isn't on this system. Search won't start until" >&2
  echo "         it is — on Arch: sudo pacman -S webkitgtk-6.0" >&2
fi

install -Dm755 search "$HOME/.local/lib/search-for-linux/search"
cat > "$HOME/.local/bin/search-for-linux" <<'LAUNCH'
#!/usr/bin/env bash
if ! ldconfig -p 2>/dev/null | grep -q libwebkitgtk-6.0.so.4; then
  export LD_LIBRARY_PATH="$HOME/.local/opt/webkitgtk-6.0/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$HOME/.local/lib/search-for-linux/search" "$@"
LAUNCH
chmod +x "$HOME/.local/bin/search-for-linux"
install -Dm644 search.svg "$HOME/.local/share/icons/hicolor/scalable/apps/app.searchbrowser.Search.svg"
install -Dm644 app.searchbrowser.Search.desktop "$HOME/.local/share/applications/app.searchbrowser.Search.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "Installed: search-for-linux"
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "note: ~/.local/bin isn't on your PATH." ;;
esac
