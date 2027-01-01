# Contributing

This is a port, not a browser of its own, and that one fact decides almost
everything below. [Search](https://github.com/driceroland/Search) is written
in Swift for the Mac by [Office Commun](https://officecommun.com); this repo
is the same browser in Rust on GTK, translated file by file.

## The one rule: port, don't design

If upstream does something a certain way, so does this — down to the
function names. That means:

- **No features upstream doesn't have.** However good the idea, it belongs
  upstream first. Open it on [their
  issues](https://github.com/driceroland/Search/issues); when it ships
  there, it gets ported here.
- **No refactors that lose the shape.** One Rust module per upstream Swift
  file, same name in snake_case: `AddressLine.swift` → `src/address_line.rs`.
  A module that merges two upstream files, or splits one, makes the next
  re-sync harder for everybody.
- **No tidying upstream's logic.** If a sum looks odd, port the odd sum and
  say so in a comment. Its tests are upstream's tests and have to pass
  unchanged.

What *is* wanted: the files still unported, the Linux replacements for Mac
APIs, bugs where the port and upstream behave differently, packaging, and
anything in [PLAN.md](PLAN.md)'s hand-off lists.

## Where to start

- [PLAN.md](PLAN.md) — the file-by-file state, the batches, and what each
  session left owed. The "HAND-OFF" lines are the open work, in order.
- [upstream-map/FILES.md](upstream-map/FILES.md) — every upstream file,
  ticked when its module and its tests are both done.
- [RULES.md](RULES.md) — what the port does differently and why.
- [`UPSTREAM`](UPSTREAM) — the upstream commit this is ported from. Read
  that tree, not `main`.

## How a change is written

1. **Tests first, from upstream.** Find the upstream test that covers what
   you are porting, bring it over as a `#[cfg(test)]` test with the same
   name in snake_case, and watch it fail. Never weaken a test to make it
   pass.
2. **Then the code**, in the module named after the upstream file, with a
   `//! Port of <File>.swift: …` line at the top saying what it covers and
   what it still owes.
3. **Comments say why.** Upstream's comments explain intent; keep that. A
   comment that restates the next line is noise.
4. **No new dependencies.** The point of this browser is staying small.
5. **Where GTK forces a difference**, write it down in the module's header
   or in RULES.md, with the behaviour that was actually observed. "GTK drops
   the click" is worth a paragraph; the next person loses a day otherwise.

## Before you open a pull request

```sh
source dev-env.sh     # only if WebKitGTK 6.0 isn't installed system-wide
tools/headless.sh cargo test   # all of it; the GTK tests crash without an X display
cargo clippy          # no new warnings
cargo fmt
```

Running the app at all needs WebKitGTK 6.0 and GTK 4.20+ — in practice Arch
or Fedora 41+. If you can't build it locally, say so in the pull request and
CI will do it.

GUI checks run headless: `tools/headless.sh` under Xvfb, never on your live
session. A popover is its own X surface, so a window screenshot misses it —
use `screen:` for those.

## Pull requests

One thing per pull request, with the upstream file or the PLAN.md line it
belongs to named in the description. Hundreds of small commits are fine and
preferred over one big one.

## Reporting a bug

Say what the browser did and what Search on the Mac does instead — that
difference *is* the bug. Include your distro, `pkg-config --modversion gtk4`
and `--modversion webkitgtk-6.0`, and the output of
`search-for-linux` from a terminal.

If it's upstream's behaviour too, it isn't a bug here: it goes to upstream.
