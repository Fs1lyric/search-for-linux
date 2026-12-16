#!/usr/bin/env python3
"""Pin fresh copies of the page scripts from the catch-up target in upstream-map/js-target/.
Run from repo root: python3 upstream-map/js_target.py ../search-upstream
(the upstream checkout must be at the tag catchup-target).

assets/js/ keeps what the Rust side fills in today: some target scripts carry {{placeholders}}
the Rust code does not know yet, so copying them over early would break pages. Each C batch
instead diffs   assets/js/X  against  upstream-map/js-target/X   and copies the new script in
along with the Rust change and its tests, then deletes the js-target copy. Scripts that did
not change are not kept, so whatever is left in js-target is still owed.

js_extract.py names a script after the nearest let/func above it, and upstream moved some of
those, so RENAMED maps the target's names back to the ones assets/js already uses. Scripts the
target adds come in under their own names."""
import os, shutil, subprocess, sys, tempfile
up = os.path.abspath(sys.argv[1])
here = os.path.dirname(os.path.abspath(__file__))
RENAMED = {
    "YouTubeAds.askLiteral.js": "YouTubeAds.page.js",   # static func page(hosts:asks:)
    "Float.canSkip.js": "Float.where_.js",
}
# Hand-made: assets/js/ExtensionExternal.script.js is ExtensionExternal.list.js with
# {{list}} spelled __LIST__, and Reader.sheet.css is a one-line string the extractor skips.
stems = sorted({f.split(".")[0] for f in os.listdir("assets/js")})
out = os.path.join(here, "js-target")
with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([sys.executable, os.path.join(here, "js_extract.py"), up, *stems],
                   cwd=tmp, check=True, stdout=subprocess.DEVNULL)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    for f in sorted(os.listdir(os.path.join(tmp, "assets/js"))):
        shutil.copy(os.path.join(tmp, "assets/js", f), os.path.join(out, RENAMED.get(f, f)))
same, changed, new = [], [], []
for f in sorted(os.listdir(out)):
    live = os.path.join("assets/js", f)
    if not os.path.exists(live):
        new.append(f)
    elif open(live).read() == open(os.path.join(out, f)).read():
        same.append(f)
        os.remove(os.path.join(out, f))   # only what a batch still has to bring in stays
    else:
        changed.append(f)
print(f"{len(same)} unchanged, {len(changed)} changed, {len(new)} new")
for f in changed: print("changed", f)
for f in new: print("new    ", f)
