# Source this before cargo: uses the system WebKitGTK 6 if installed, else the
# unpacked copy in ~/.local/opt/webkitgtk-6.0 (helpers reached via ~/.wkgtk-6.0).
if ! pkg-config --exists webkitgtk-6.0 2>/dev/null; then
  W="$HOME/.local/opt/webkitgtk-6.0/usr"
  export PKG_CONFIG_PATH="$W/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  export LD_LIBRARY_PATH="$W/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  export GI_TYPELIB_PATH="$W/lib/girepository-1.0"
fi
