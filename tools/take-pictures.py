"""Takes the pictures for the README, without a window. Needs the made-up PC of make-world.py; T: and X: are lent to it meanwhile.
Usage: python tools/take-pictures.py <the folder of make-world.py> <where to put them> [names]"""
import os, shutil, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from PIL import Image
HERE = os.path.dirname(os.path.abspath(__file__)); EXE = os.environ.get("TIDE_EXE") or os.path.join(HERE, r"..\target\release\tide.exe"); WORLD, OUT = map(os.path.abspath, sys.argv[1:3]); ONLY = sys.argv[3:]
PREFS = """version=4
words=no
makers=no
stay=no
colls=own
toured=yes
code=yes
coll=downloads|all|no|0|Downloads
from=7fc8b8|T:\\Downloads
from=e9a85c|X:\\Downloads
coll=shots|pictures|no|1|Screenshots
from=7fc8b8|T:\\Screenshots
from=e9a85c|X:\\Phone\\Screenshots
pin=T:\\Documents
pin=T:\\Pictures
pin=T:\\Code\\lighthouse
"""
BIG = "1440x880@1.25"
SHOTS = {
    "home": (BIG, ["wait 1500"]),
    "preview": (BIG, [r"go T:\Pictures", "wait 900", "pick Morning over the bay.jpg", "wait 1200"]),
    "notes": (BIG, [r"go T:\Documents", "wait 700", "pick A week by the sea.md", "wait 900"]),
    "table": (BIG, [r"go T:\Downloads", "wait 700", "pick ferry-season.xlsx", "wait 900"]),
    "code": (BIG, [r"go T:\Code\lighthouse\src", "wait 700", "pick main.rs", "wait 900"]),
    "wall": (BIG, [r"go T:\Pictures", "wait 400", "view 5", "wait 1800"]),
    "collection": (BIG, ["place downloads", "wait 900", "pick postcard.jpg", "wait 900"]),
    "columns": (BIG, [r"go T:\Documents\Garden", "view 3", "wait 1200"]),
    "two": (BIG, [r"go T:\Downloads", "wait 500", "view 4", "wait 500", r"go X:\Downloads", "wait 700"]),
    "time": (BIG, [r"go T:\Pictures", "wait 400", "view 6", "wait 1500"]),
    "board": (BIG, ["place projects", "wait 1500", "view 7", "wait 900"]),
    "list": (BIG, [r"go T:\Pictures", "wait 400", "view 2", "wait 900"]),
    "search": (BIG, ["type pictures over 100 kb", "wait 900"]),
    "menu": (BIG, [r"go T:\Pictures", "wait 900", "pick Lake at noon.jpg", "wait 1000", "right 560,330", "wait 500"]),
    "settings": (BIG, ["setup look", "wait 900"]),
    "light": (BIG, ["set look paper", r"go T:\Documents", "wait 900", "pick A week by the sea.md", "wait 900"]),
    "small": ("620x460@1.5", [r"go T:\Pictures", "wait 900"]),
}
def take(n):
    size, a = SHOTS[n]; st = os.path.join(WORLD, "stores", n); shutil.rmtree(st, ignore_errors=True); os.makedirs(st); open(os.path.join(st, "tide.txt"), "w", encoding="utf8", newline="\n").write(PREFS)
    p = os.path.join(OUT, n); os.makedirs(OUT, exist_ok=True); w, h = size.split("@")[0].split("x"); k = float(size.split("@")[1]); size = f"{int(int(w) * k)}x{int(int(h) * k)}@{k}"
    e = dict(os.environ, TIDE_STORE=st, TIDE_LIVE="1", TIDE_WORLD=r"T:\=Home=212=476;X:\=Laptop=31=238")
    r = subprocess.run([EXE, "--still", size, os.path.join(WORLD, "wall.bmp"), "ready", *a, f"shot {p}.bmp"], env=e, capture_output=True, timeout=90, creationflags=0x08000000)
    if not os.path.exists(p + ".bmp"): return f"{n}: no picture\n{(r.stdout + r.stderr).decode('utf8', 'replace')[-600:]}"
    Image.open(p + ".bmp").convert("RGB").save(p + ".png", optimize=True); os.remove(p + ".bmp"); return n
def film():
    """A few things done one after the other, as a moving picture. A string is done; a number is watched for so many tenths of a second."""
    f = os.path.join(WORLD, "film"); shutil.rmtree(f, ignore_errors=True); os.makedirs(f); a = []; n = 0
    story = [12, *[x for c in "pictures last week" for x in ("type " + c, 1)], 9, "key 28", 5, "key 28", 5, "key 28", 11, "key 1B", "place downloads", 9, "pick postcard.jpg", 14, r"go T:\Pictures", 9, "view 5", 16, "view 1", r"go T:\Documents", 5, "pick A week by the sea.md", 16, "set look paper", 14]
    for x in story:
        if isinstance(x, str): a.append(x); continue
        # Movement is over after a second; after that one picture stands for the rest.
        for i in range(min(x * 2, 16)): a += ["wait 45", f"shot {f}\\{n:04}.bmp"]; n += 1
        if x > 8: a += [f"wait {(x - 8) * 100}", f"shot {f}\\{n:04}.bmp"]; n += 1
    st = os.path.join(WORLD, "stores", "film"); shutil.rmtree(st, ignore_errors=True); os.makedirs(st); open(os.path.join(st, "tide.txt"), "w", encoding="utf8", newline="\n").write(PREFS)
    subprocess.run([EXE, "--still", "1200x740@1", os.path.join(WORLD, "wall.bmp"), "ready", "wait 1500", *a], env=dict(os.environ, TIDE_STORE=st, TIDE_LIVE="1", TIDE_WORLD=r"T:\=Home=212=476;X:\=Laptop=31=238"), timeout=120, creationflags=0x08000000, stdout=subprocess.DEVNULL)
    v = sorted(os.listdir(f)); t = [os.stat(os.path.join(f, x)).st_mtime for x in v]; im = [Image.open(os.path.join(f, x)).convert("RGB") for x in v]
    # As long as it took, picture by picture; equal ones become one.
    keep, long = [im[0]], [0]
    for i in range(1, len(im)):
        long[-1] += round((t[i] - t[i - 1]) * 1000)
        if im[i].tobytes() != keep[-1].tobytes(): keep.append(im[i]); long.append(0)
    long[-1] += 1500; keep[0].save(os.path.join(OUT, "demo.webp"), save_all=True, append_images=keep[1:], duration=long, loop=0, quality=72, method=4); shutil.rmtree(f); return f"demo: {len(keep)} pictures, {sum(long) / 1000:.1f} s, {os.path.getsize(os.path.join(OUT, 'demo.webp')) // 1024} KB"
lent = []
try:
    for l in "TX":
        if os.path.exists(l + ":\\"): sys.exit(f"{l}: is in use")
        subprocess.run(["subst", l + ":", os.path.join(WORLD, l)], check=True); lent.append(l)
    with ThreadPoolExecutor(5) as p: print(*p.map(take, [n for n in SHOTS if not ONLY or n in ONLY]), sep="\n")
    if not ONLY or "demo" in ONLY: print(film())
finally:
    for l in lent: subprocess.run(["subst", l + ":", "/D"])
