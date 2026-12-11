#!/usr/bin/env python3
"""Pull Settings' groups and rows out of upstream's SettingsIndex.swift and
which rows are plain switches out of Settings.swift, into assets/settings.json.
Run from the repo root: python3 upstream-map/settings_index.py ../search-upstream"""
import json, re, sys
up = sys.argv[1] + "/Sources/Search/"
idx = open(up + "SettingsIndex.swift").read()
st = open(up + "Settings.swift").read()
pages = re.search(r"case general, appearance[^\n]*", st).group(0).replace("case ", "").split(", ")
groups = [dict(zip(("id", "page", "title", "icon"), m)) for m in
          re.findall(r'\.init\(id: "([^"]+)", page: \.(\w+), title: "([^"]+)", icon: "([^"]+)"\)', idx)]
def field(block, name):
    m = re.search(name + r': "((?:[^"\\]|\\.)*)"', block)
    return m.group(1).replace('\\"', '"') if m else None
items = []
for m in re.finditer(r'\.init\(id: "([^"]+)", group: "([^"]+)"(.*?)\)(?:,\n|\n\s*\])', idx, re.S):
    block = m.group(3)
    keys = re.search(r'keys: \[([^\]]*)\]', block)
    words = re.search(r'words: \[([^\]]*)\]', block)
    items.append({
        "id": m.group(1), "group": m.group(2),
        "title": field(block, "title"), "detail": field(block, "detail") or "",
        "keys": re.findall(r'"([^"]+)"', keys.group(1)) if keys else [],
        "more": field(block, "more"),
        "words": re.findall(r'"([^"]+)"', words.group(1)) if words else [],
        "findOnly": "findOnly: true" in block, "note": "kind: .note" in block,
    })
switches = dict(re.findall(r'case "([^"]+)": Switch\(on: \$prefs\.(\w+)\)', st))
# A row drawn by a small view of its own that is still a switch plus a line
# or a menu beside it (ScreenshotsSwitch, SiteStylesControl): the pref comes
# from that view's own Switch.
for row, view in re.findall(r'case "([^"]+)": (\w+)\(prefs: prefs\)', st):
    # The view may live in its own file (ScreenshotsSwitch in Screenshots.swift).
    where = st
    if 'struct ' + view not in where:
        import glob
        for f in glob.glob(up + '*.swift'):
            text = open(f).read()
            if 'struct ' + view in text: where = text; break
    body = re.search(r'struct ' + view + r': View \{.*?\n\}', where, re.S)
    if not body: continue
    pref = re.search(r'Switch\(on: \$prefs\.(\w+)\)', body.group(0)) if body else None
    if pref: switches[row] = pref.group(1)
for it in items:
    if it["id"] in switches: it["switch"] = switches[it["id"]]
json.dump({"pages": pages, "groups": groups, "items": items}, open("assets/settings.json", "w"), indent=1)
print(len(pages), "pages,", len(groups), "groups,", len(items), "rows,", sum("switch" in i for i in items), "switches")
