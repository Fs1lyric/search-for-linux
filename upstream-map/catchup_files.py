#!/usr/bin/env python3
"""Print the "Catch-up to 1.0.29" checklist for FILES.md. Run from repo root:
   python3 upstream-map/catchup_files.py ../search-upstream >> upstream-map/FILES.md
Each upstream file new or changed between the tags port-base and catchup-target goes to the
C batch whose list in CATCHUP.md names it. Changed files nobody names go to C10 (the long tail).
Changes to files that FILES.md marks dropped ([-]) are left out, as CATCHUP.md's rules say."""
import re, subprocess, sys
up = sys.argv[1]
git = lambda *a: subprocess.run(["git", "-C", up, *a], capture_output=True, text=True, check=True).stdout

plan = open("upstream-map/CATCHUP.md").read()
plan = plan[plan.index("## Batches"):plan.index("## Order and size")]
named = {}  # Swift file stem -> batch id
titles = {}
for block in re.split(r"\n(?=\*\*C\d+ )", plan)[1:]:
    head = re.match(r"\*\*(C\d+) ([^*]+?)\.?\*\*", block)
    bid = head.group(1)
    titles[bid] = head.group(2).replace("`", "").strip(" .")
    if bid == "C0":
        continue
    for stem in re.findall(r"`([A-Z][A-Za-z]+)(?:\.swift)?`", block):
        named.setdefault(stem, bid)

files_md = open("upstream-map/FILES.md").read()
dropped = set(re.findall(r"^- \[-\] `(\w+)\.swift`", files_md, re.M))

rows = {b: {"New": [], "Changed": []} for b in titles}
removed = []
stat = {}
for line in git("diff", "--numstat", "port-base", "catchup-target", "--", "Sources/Search").splitlines():
    a, d, path = line.split("\t")
    stat[path] = int(a) + int(d)
for line in git("diff", "--name-status", "port-base", "catchup-target", "--", "Sources/Search").splitlines():
    kind, path = line.split("\t")
    if not path.endswith(".swift"):
        continue
    stem = path.rsplit("/", 1)[1][:-6]
    if kind == "D":
        removed.append(stem); continue
    if stem in dropped:
        continue
    if kind == "A":
        n = git("show", f"catchup-target:{path}").count("\n")
        rows[named.get(stem, "C11")]["New"].append((stem, n, "lines"))
    else:
        rows[named.get(stem, "C10")]["Changed"].append((stem, stat[path], "changed"))

total_new = sum(len(r["New"]) for r in rows.values())
total_changed = sum(len(r["Changed"]) for r in rows.values())
print("\n## Catch-up to 1.0.29 (upstream `6d531e9` to `408f6139`)\n")
print("Plan and rules: CATCHUP.md. Tick a file when its upstream change is in the Rust module and that change's")
print(f"upstream tests are ported too. {total_new} new files, {total_changed} changed ported files; changes to dropped files are")
print("skipped. Numbers are lines for new files and lines added + removed for changed ones.\n")
for bid, title in titles.items():
    r = rows[bid]
    if not (r["New"] or r["Changed"]):
        continue
    print(f"### {bid} {title}\n")
    for label in ("New", "Changed"):
        if r[label]:
            print(f"{label}:\n")
            for stem, n, _ in sorted(r[label], key=lambda x: (-x[1], x[0])):
                print(f"- [ ] `{stem}.swift` ({n:,})")
            print()
    if bid == "C9" and removed:
        print("Removed upstream (delete the Rust module):\n")
        for stem in sorted(removed):
            print(f"- [ ] `{stem}.swift`")
        print()
