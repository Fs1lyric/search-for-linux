import re,subprocess,sys
def snake(n): return re.sub(r'(?<!^)(?=[A-Z])','_',n).lower()
tree=subprocess.run(["bash","-c","cat $(find src -name '*.rs')"],capture_output=True,text=True).stdout
for f in ["Browser.swift","Tab.swift"]:
    path="../search-upstream/Sources/Search/"+f
    lines=open(path).read().split("\n")
    seen=set()
    print("\n##### "+f)
    for i,l in enumerate(lines):
        m=re.search(r'\bfunc\s+([A-Za-z_][A-Za-z0-9_]*)',l)
        if not m: continue
        n=m.group(1)
        if n in seen: continue
        seen.add(n)
        if snake(n) in tree or n in tree: continue
        print(f"{i+1}\t{n}\t{l.strip()[:110]}")
