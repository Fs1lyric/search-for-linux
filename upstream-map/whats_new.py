#!/usr/bin/env python3
"""Pull What's New's releases and every version's notes out of upstream's
WhatsNew.swift into assets/whats-new.json, word for word.
Run from the repo root: python3 upstream-map/whats_new.py ../search-upstream"""
import json, re, sys
src = open(sys.argv[1] + "/Sources/Search/WhatsNew.swift").read()

releases = re.findall(r'Release\(version: "([^"]+)"\)', src)

def swift_string(text):
    """One Swift "…" literal's value."""
    return text.replace('\\"', '"').replace("\\\\", "\\")

def lines_of(block, name):
    m = re.search(name + r': \[(.*?)\n?\s*\]', block, re.S)
    if not m:
        return []
    return [swift_string(s) for s in re.findall(r'"((?:[^"\\]|\\.)*)"', m.group(1))]

notes = []
for m in re.finditer(r'Notes\(\s*\n?\s*version: "([^"]+)", date: "([^"]*)",\s*\n\s*headline: "((?:[^"\\]|\\.)*)",(.*?)\n\s*\)(?:,|\n\s*\])', src, re.S):
    version, date, headline, block = m.groups()
    notes.append({
        "version": version, "date": date, "headline": swift_string(headline),
        "new": lines_of(block, "new"),
        "better": lines_of(block, "better"),
        "fixed": lines_of(block, "fixed"),
    })

out = {"releases": releases, "notes": notes}
with open("assets/whats-new.json", "w") as f:
    json.dump(out, f, indent=1, ensure_ascii=False)
    f.write("\n")
print(len(releases), "releases,", len(notes), "versions' notes")
