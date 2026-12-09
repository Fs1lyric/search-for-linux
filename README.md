# Search for Linux

[Search](https://searchbrowser.app) is a small, quiet web browser for the Mac, made by [Office Commun](https://officecommun.com). This is that browser on Linux — the same code, translated file by file from Swift to Rust, with the same screens and the same names.

![Search for Linux, with its tabs down the left and a page taking the rest of the window](.github/screenshot.png)

Not affiliated with Office Commun. They wrote the browser; this moves it across.

---

## What it is

A browser with nothing in the way. A row of tabs — down the left, or across the top if you prefer — and the page. No toolbar, no start page, no sidebar of suggestions, no account to sign into. You type an address or a few words in one field and you are on the page.

It runs on **WebKitGTK**, which is WebKit — the same engine the Mac version uses, built for Linux. So there's no second copy of Chromium to download, update and keep in memory.

I started this because I wanted this browser and it only existed for the Mac. The rule I set myself: port, don't design. If upstream does something a certain way, so does this, down to the function names. Nothing added, nothing simplified.

## What works

- **One field.** Type an address and you go there; type words and you search. It finishes addresses from your own history and sends nothing anywhere until you press Return.
- **Tabs that stay out of the way.** Down the left or across the top (`Ctrl+Shift+S`). Pin the pages you keep open all day and they shrink to a letter or their icon. Tabs from your last session come back instantly and cost nothing until you click them. `Ctrl+K` lists what's open by name.
- **Spaces.** Separate sets of tabs with their own colour and their own sign-ins. `Ctrl+Alt+1`–`9` to jump.
- **An ad blocker that runs before the page.** Trackers and ad networks are stopped at the network level, so there's nothing to render and nothing to slow down. On by default, off per site if something breaks.
- **Hide anything, for good.** `Ctrl+Shift+H`, then click a cookie banner, a newsletter overlay, a rail of "related" nonsense — it goes, and it's still gone on that site next time, before the page has drawn a frame.
- **Reading mode.** `Ctrl+Shift+R` strips a page down to the article.
- **Video that follows you.** `Ctrl+Shift+P` lifts the video out of the page into its own small window.
- **Two pages side by side.** `Ctrl+Alt+N`, up to four panes, saved with your session.
- **Peek at a link.** Shift-click and it opens in a panel over the page. Escape puts it away, or keep it as a tab.
- **Passwords, in your keyring.** Search offers to save a sign-in once it has actually worked, and offers your saved accounts under the field when you click it — never filling anything on its own. They live in your desktop's keyring through the Secret Service, not in a file.
- **Bring things over.** History, passwords and pins from Firefox or Zen, in one click, in Settings › General.
- **Bookmarks, history, downloads** — each a panel, each searchable, each one keystroke away.
- **Light and dark**, following your desktop.
- **Tabs that sleep.** Left alone long enough they let go of their memory, and longer still they close, at whatever pace you set.

## What's missing

Honestly, because you'd find out anyway:

- **Translate.** The Mac has an on-device translator; Linux doesn't. Nothing to call.
- **Smart quotes and text replacement.** WebKitGTK has no text substitution.
- **Chrome extensions.** Upstream runs them on WebKit's extension engine, which WebKitGTK doesn't have.
- **Finding a stuck page.** WebKitGTK won't tell you which web process belongs to which view, so a hung page can't be matched to its tab.
- **More than one window.** Upstream only has one too — but its code for a second one has nowhere to go here yet.
- **Dark pages** (`Ctrl+Shift+D`) recolour links but leave some backgrounds white. Known, being looked at.
- **Picture-in-picture won't stay on top** on Wayland. A Hyprland window rule does it.
- **Imported bookmarks** are read but not yet kept.

Still in progress: a function-by-function pass over the two biggest upstream files. It runs, but it isn't finished, and I'd rather say so than let you find the hole yourself.

## Getting it

### The quick way: a prebuilt binary

x86_64, built in CI on Arch against WebKitGTK 6.0 and GTK 4.20+:

```sh
curl -fsSL https://raw.githubusercontent.com/Fs1lyric/search-for-linux/master/install-binary.sh | bash
```

That pulls the newest release's tarball and installs it for this user — no clone, no Rust toolchain. Pass a tag (`... | bash -s v0.1.0`) to pin a version, or grab the tarball from [Releases](https://github.com/Fs1lyric/search-for-linux/releases), unpack it and run `./install.sh`. WebKitGTK 6.0 still has to be on the system (`sudo pacman -S webkitgtk-6.0`); the binary links against the system's copy, so a distro with an older GTK needs the source build below.

### From source

You need WebKitGTK 6.0, GTK 4.20 or newer, and a Rust toolchain. Arch has all three today:

```sh
sudo pacman -S webkitgtk-6.0 rust
```

Elsewhere, check your GTK is new enough (`pkg-config --modversion gtk4`) before you start — Ubuntu 24.04 and Debian 12 ship 4.14, which is too old, and you'd be building GTK yourself. Fedora 41 and later are fine.

Then:

```sh
git clone https://github.com/Fs1lyric/search-for-linux
cd search-for-linux
./install.sh
```

That builds it in release and puts it in `~/.local/bin/search-for-linux`, with an icon and a desktop entry called Search. Your things live in `~/.config/search/` and `~/.local/share/search/`, in the same JSON files the Mac version uses.

## Keyboard

Upstream's shortcuts, with ⌘ as Ctrl and ⌥ as Alt.

| | |
|---|---|
| `Ctrl+L` address · `Ctrl+K` switch tab · `Ctrl+T` new tab · `Ctrl+W` close · `Ctrl+Shift+T` reopen | `Ctrl+Shift+S` tabs left or top · `Ctrl+S` fold the column away · `Ctrl+Shift+B` bookmark |
| `Ctrl+Shift+R` reading mode · `Ctrl+Shift+P` float the video · `Ctrl+Shift+H` hide something · `Ctrl+Shift+U` what's hidden here | `Ctrl+F` find · `Ctrl+D` duplicate tab · `Ctrl+Alt+N` split |
| `Ctrl+Y` history · `Ctrl+Shift+J` downloads · `Ctrl+Alt+L` passwords · `Ctrl+,` settings | `Ctrl+Alt+1`–`9` spaces · `Ctrl+Alt+←` `→` between them |

## How it's built

One Rust module per upstream Swift file, same name in snake_case: `AddressLine.swift` → `src/address_line.rs`. Upstream's tests come over first and have to fail before the code is written. The commit it's ported from is pinned in [`UPSTREAM`](UPSTREAM), so re-syncing means bumping that and porting the diff. The rules are in [RULES.md](RULES.md), the file-by-file state in [PLAN.md](PLAN.md).

Where a Mac API has no Linux equivalent, the replacement lives in `src/platform/` and still follows upstream's shape: AppKit views become GTK widgets, the keychain becomes the Secret Service, the media keys become MPRIS.

## Help, and other people

- **[Discussions](https://github.com/Fs1lyric/search-for-linux/discussions)** — questions about building it, your distro, your config, or just showing what you've got running. Start here if it isn't a bug.
- **[Issues](https://github.com/Fs1lyric/search-for-linux/issues)** — where this behaves differently from Search on the Mac, and upstream files that aren't ported yet.
- **[CONTRIBUTING.md](CONTRIBUTING.md)** — the one rule is *port, don't design*. [PLAN.md](PLAN.md)'s hand-off lists are the open work, in order.
- **[SECURITY.md](SECURITY.md)** — it's a browser; report anything privately, not as an issue.
- **[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)** — be decent.

New browser features go [upstream](https://github.com/driceroland/Search/issues), not here. This repo only ports what Search already does.

## Sponsoring

If you use this, [sponsoring it](https://github.com/sponsors/Fs1lyric) pays for the time to keep porting — there are still files to go, and every upstream release is a new diff to translate.

That money funds the Linux port only. Office Commun wrote Search and are not involved in this repo; if you want to support *the browser*, support them.

## Thanks

To [Office Commun](https://officecommun.com) for writing [Search](https://github.com/driceroland/Search) and for putting it under MIT, which is the only reason this exists.

## License

MIT, same as upstream — see [LICENSE](LICENSE). "Search" and the app icon are Office Commun's; this keeps their copyright. Rename a fork before you distribute it under another name.
