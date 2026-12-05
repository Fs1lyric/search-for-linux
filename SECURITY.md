# Security

## What this is

A web browser. It renders untrusted pages, keeps your history and your
sign-ins, and talks to your keyring. Bugs here matter, and a port can
introduce one the Mac version doesn't have.

## Reporting

**Don't open a public issue.** Use a [private security
advisory](https://github.com/Fs1lyric/search-for-linux/security/advisories/new);
that reaches the maintainer and nobody else.

Useful in a report: what an attacker gets, the smallest page or steps that
show it, your distro, and `pkg-config --modversion webkitgtk-6.0`.

Expect a first reply within a week. This is a one-person project with no
on-call: urgent and slow are both real here, so a report that needs a fast
answer should say so.

## What's in scope

- Anything where this port is weaker than upstream Search: a check that was
  ported wrong, a permission not asked for, data written where it shouldn't
  be.
- The password and form code (`src/vault.rs`, `src/forms.rs`), the
  extensions sandbox (`src/extension_sandbox.rs`), the shield and privacy
  rules, and anything touching the Secret Service or the filesystem.
- The install script and the packaging.

## What isn't

- **WebKitGTK and GTK themselves.** Report engine bugs to
  [WebKit](https://bugs.webkit.org) and
  [GTK](https://gitlab.gnome.org/GNOME/gtk/-/issues).
- **Upstream's own design**, where this port faithfully copies it. Those go
  to [Office Commun](https://github.com/driceroland/Search). If you aren't
  sure which it is, send it here and it'll be forwarded.
- Anything that needs an attacker who is already running code as you.

## Versions

Only the current `master` is fixed. There are no release branches to back-port
to; a fix lands on master and the install script picks it up on the next build.
