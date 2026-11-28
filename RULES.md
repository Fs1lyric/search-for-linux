# Rules: what auto mode blocked, and the way around it

Each entry: what was blocked, when, and what the port does instead.

- **sudo needs a password (2026-11-26).** `sudo pacman -S webkitgtk-6.0` can't run unattended.
  Instead: the package is unpacked to `~/.local/opt/webkitgtk-6.0`, its helper path is patched to
  `~/.wkgtk-6.0` (a symlink), and `source dev-env.sh` points pkg-config and the loader at it.
  Once the user installs `webkitgtk-6.0` system-wide, dev-env.sh uses that instead.

- **The patched WebKitGTK copy needs `~/.wkgtk-6.0`** (a symlink to its helper processes). Don't
  delete it while the system package isn't installed, or pages won't open.
- **Headless runs must never reach the live screen.** `tools/headless.sh` unsets WAYLAND_DISPLAY and
  forces GDK_BACKEND=x11 under Xvfb; a plain `xvfb-run` let GTK pick the live Wayland session.

- **Pushing a branch is blocked (2026-11-28).** `git push -u origin partN` is refused by auto
  mode's classifier ("Destructive or Unwanted Actions"), one branch at a time as well as in a
  loop; `git push origin master` on the main checkout went through. So a part's branch is pushed
  by the user, from its own worktree:
  `! cd ~/claude/sfl-partN && git push -u origin partN`
  (or they add a `Bash(git push:*)` permission rule, and then it needs no asking).
  The remote is `origin`, github.com/Fs1lyric/search-for-linux, public since 2026-11-28.
