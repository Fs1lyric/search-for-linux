#!/usr/bin/env bash
# Run a command off-screen: Xvfb + its own D-Bus, never the live Wayland session.
set -euo pipefail
cd "$(dirname "$0")/.."
source ./dev-env.sh
exec env -u WAYLAND_DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u XDG_SESSION_TYPE \
  GDK_BACKEND=x11 GTK_A11Y=none NO_AT_BRIDGE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 \
  GSK_RENDERER=cairo XDG_CURRENT_DESKTOP=none GTK_USE_PORTAL=0 \
  xvfb-run -a -s "-screen 0 1440x900x24" dbus-run-session -- "$@"
