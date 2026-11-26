#!/usr/bin/env python3
"""Copy the page scripts out of upstream Swift files verbatim.

Every Swift multi-line string (between \"\"\" lines) is written to
assets/js/<File>.<name>.js, where <name> is the static let/func it belongs to.
Interpolations \\(expr) become {{expr}} for the Rust side to fill in, and
Swift's escapes (\\\\, \\", \\n…) are undone so the file is the JS that ran.
Run: python3 upstream-map/js_extract.py ../search-upstream File1 File2 …"""
import os, re, sys
up = sys.argv[1] + "/Sources/Search/"
os.makedirs("assets/js", exist_ok=True)
def unescape(s):
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            n = s[i + 1]
            if n == "(":
                depth, j = 1, i + 2
                while j < len(s) and depth:
                    depth += {"(": 1, ")": -1}.get(s[j], 0); j += 1
                out.append("{{" + s[i + 2:j - 1] + "}}"); i = j; continue
            out.append({"n": "\n", "t": "\t", "\\": "\\", '"': '"', "'": "'", "0": "\0", "r": "\r"}.get(n, "\\" + n)); i += 2; continue
        out.append(c); i += 1
    return "".join(out)
for name in sys.argv[2:]:
    src = open(up + name + ".swift").read().split("\n")
    owner, n, i = "string", 0, 0
    while i < len(src):
        line = src[i]
        m = re.search(r"(?:static |private |nonisolated |fileprivate )*(?:let|var|func) (\w+)", line)
        if m: owner = m.group(1)
        raw = line.rstrip().endswith('#"""')
        if line.rstrip().endswith('"""') and line.count('"""') == 1:
            j = i + 1
            while not src[j].strip().startswith('"""'): j += 1
            indent = len(src[j]) - len(src[j].lstrip())
            body = "\n".join(l[indent:] for l in src[i + 1:j])
            if not raw:
                body = re.sub(r"\\\n", "", body)
            n += 1
            path = f"assets/js/{name}.{owner}.js"
            if os.path.exists(path) and n > 1: path = f"assets/js/{name}.{owner}.{n}.js"
            # A raw string (#"""…"""#) is as written; only \#(expr) is a hole.
            text = re.sub(r"\\#\(([^()]*)\)", r"{{\1}}", body) if raw else unescape(body)
            open(path, "w").write(text + "\n")
            print(path, j - i - 1, "lines")
            i = j
        i += 1
