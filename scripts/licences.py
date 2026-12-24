"""Writes app/src/licences.txt: every part Iterum ships, with the licence text its makers ask for.

Run it after a dependency changed: python scripts/licences.py
"""
import collections, json, pathlib, re, subprocess

root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"], cwd=root))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
own = [i for i in meta["workspace_members"]]
# What is compiled into the programs: neither test tools nor build tools.
seen, todo = set(), list(own)
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

found = []
def add(name, version, licence, folder):
    texts = [f.read_text("utf-8", "replace").strip() for f in sorted(folder.iterdir()) if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)", f.name) and not f.name.endswith((".rs", ".py"))]
    found.append((name, version, licence or "see its text", texts))

for i in seen - set(own):
    p = packages[i]
    add(p["name"], p["version"], p["license"], pathlib.Path(p["manifest_path"]).parent)
lock = json.loads((root / "package-lock.json").read_text("utf-8"))["packages"]
for path, p in lock.items():
    if path.startswith("node_modules/") and not p.get("dev") and not p.get("link") and not p.get("optional"):
        folder = root / path
        if folder.exists():
            add(path.removeprefix("node_modules/"), p["version"], p.get("license"), folder)
for f in sorted((root / "design/public/fonts").glob("*")):
    if re.search(r"(?i)ofl|licen", f.name):
        found.append((f.stem, "font", "OFL-1.1", [f.read_text("utf-8").strip()]))

found.sort(key=lambda x: x[0].lower())
by_text = collections.OrderedDict()
for name, version, licence, texts in found:
    for t in texts:
        by_text.setdefault(re.sub(r"\s+", " ", t), [t, []])[1].append(f"{name} {version}")
out = ["Iterum is built with the work of many people. These are the parts it ships, and their licences.", ""]
out += [f"{n} {v}: {l}" for n, v, l, _ in found]
for t, who in by_text.values():
    out += ["", "=" * 78, ", ".join(dict.fromkeys(who)), "=" * 78, "", t]
(root / "app/src/licences.txt").write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(len(found), "parts,", len(by_text), "texts")
