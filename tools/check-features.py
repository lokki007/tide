"""One check per feature of 0.4, with the real program but without a window, several at a time.
Files are made in a scratch folder, and the clipboard belongs to a window station of its own, so the one in use stays as it is.
The numbers up to 100 are those of the list 0.4 was made from. 29 (the windows of last time) and 95 (where Windows lays windows
out) need real windows: check-reader.py has them. Taken out again: 12 20 26 27 35 50 54 55 62 66 67 68 71 72 74 75 76 78 86 94.
Usage: python tools/check-features.py <scratch folder> [numbers of features, such as 1 13 41]"""
import ctypes as C, ctypes.wintypes as W, io, os, re, shutil, struct, subprocess, sys, threading, time, traceback, wave, zipfile, zlib
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); EXE = (os.environ.get("TIDE_EXE") or os.path.join(HERE, r"..\target\release\tide.exe")); PICS = os.path.join(HERE, r"..\crates\core\tests\pics")
k, u = C.windll.kernel32, C.windll.user32

if len(sys.argv) < 2: sys.exit(__doc__)
if sys.argv[1] != "--inside":
    # The same again on a window station of its own: it has its own clipboard.
    for f in (u.CreateWindowStationW, u.CreateDesktopW, u.GetProcessWindowStation): f.restype = C.c_void_p
    u.SetProcessWindowStation.argtypes = [C.c_void_p]; u.GetUserObjectInformationW.argtypes = [C.c_void_p, C.c_int, C.c_void_p, W.DWORD, C.c_void_p]
    was = u.GetProcessWindowStation(); st = u.CreateWindowStationW(None, 0, 0xF037F, None); assert st, C.GetLastError()
    u.SetProcessWindowStation(st); assert u.CreateDesktopW("d", None, None, 0, 0xF01FF, None); u.SetProcessWindowStation(was)
    name = C.create_unicode_buffer(200); u.GetUserObjectInformationW(st, 2, name, 400, None)
    class S(C.Structure): _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desk", W.LPWSTR), ("t", W.LPWSTR)] + [(x, W.DWORD) for x in "abcdefgh"] + [("sh", W.WORD), ("r2", W.WORD), ("r3", C.c_void_p), ("i", C.c_void_p), ("o", C.c_void_p), ("e", C.c_void_p)]
    class I(C.Structure): _fields_ = [("p", C.c_void_p), ("t", C.c_void_p), ("a", W.DWORD), ("b", W.DWORD)]
    out = os.path.join(os.path.abspath(sys.argv[1]), "features.txt"); os.makedirs(os.path.dirname(out), exist_ok=True)
    s, i = S(), I(); s.cb = C.sizeof(S); s.desk = name.value + "\\d"
    line = subprocess.list2cmdline([sys.executable, os.path.abspath(__file__), "--inside", out, *sys.argv[1:]])
    assert k.CreateProcessW(None, C.create_unicode_buffer(line), None, None, False, 0x08000000, None, None, C.byref(s), C.byref(i)), C.GetLastError()
    k.WaitForSingleObject.argtypes = [C.c_void_p, W.DWORD]; k.GetExitCodeProcess.argtypes = [C.c_void_p, C.c_void_p]; k.TerminateProcess.argtypes = [C.c_void_p, W.UINT]
    if k.WaitForSingleObject(i.p, 600_000): k.TerminateProcess(i.p, 9)
    x = W.DWORD(); k.GetExitCodeProcess(i.p, C.byref(x)); sys.stdout.reconfigure(encoding="utf8", errors="replace"); print(open(out, encoding="utf8").read()); sys.exit(x.value)
OUT = open(sys.argv[2], "w", encoding="utf8", buffering=1); sys.stdout = sys.stderr = OUT
ROOT = os.path.join(os.path.abspath(sys.argv[3]), f"features-{os.getpid()}"); ONLY = {int(x) for x in sys.argv[4:]}
os.makedirs(ROOT)
CLIP = threading.Lock(); SAID = threading.Lock()

# ---- files to look at ----
def png(w, h, f, more=b""):
    def part(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    rows = b"".join(b"\0" + b"".join(bytes(f(x, y)) for x in range(w)) for y in range(h))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + more + part(b"IDAT", zlib.compress(rows, 1)) + part(b"IEND", b"")
def flat(w, h, c=(90, 120, 160)):
    def part(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress((b"\0" + bytes(c) * w) * h, 1)) + part(b"IEND", b"")
def scene(shift=0, dim=0):
    """Something with shapes in it, so that two of them can look alike or not."""
    def f(x, y):
        a = 220 if (x - 40 - shift) ** 2 + (y - 40) ** 2 < 500 else 60 + x // 2
        return (max(0, a - dim), max(0, 40 + y * 2 - dim) % 256, 200 if x > 70 and y > 50 else 30)
    return png(120, 90, f)
def sound(sec=3):
    b = io.BytesIO(); w = wave.open(b, "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(8000); w.writeframes(b"\0\1" * 8000 * sec); w.close(); return b.getvalue()
def pdf(n):
    o = ["<</Type/Catalog/Pages 2 0 R>>", f"<</Type/Pages/Count {n}/Kids[{' '.join(f'{4 + 2 * i} 0 R' for i in range(n))}]>>", "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    for i in range(n): t = f"BT /F1 40 Tf 60 700 Td (Page number {i + 1}) Tj ET"; o += [f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 3 0 R>>>>/Contents {5 + 2 * i} 0 R>>", f"<</Length {len(t)}>>stream\n{t}\nendstream"]
    b, at = "%PDF-1.4\n", []
    for i, x in enumerate(o): at.append(len(b)); b += f"{i + 1} 0 obj\n{x}\nendobj\n"
    end = len(b); b += f"xref\n0 {len(o) + 1}\n0000000000 65535 f \n" + "".join(f"{a:010} 00000 n \n" for a in at) + f"trailer<</Size {len(o) + 1}/Root 1 0 R>>\nstartxref\n{end}\n%%EOF"
    return b.encode()
def pack(v):
    b = io.BytesIO(); z = zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED)
    for n, d in v.items(): z.writestr(n, d)
    z.close(); return b.getvalue()
def sheet():
    ns = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
    return pack({"[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/></Types>',
        "_rels/.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook {ns} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Costs" sheetId="1" r:id="r1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": f'<worksheet {ns}><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Price</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Lamp</t></is></c><c r="B2"><v>42</v></c></row></sheetData></worksheet>'})
def photo(turn=None, camera=True):
    """A real JPEG with what a camera writes beside it."""
    b = open(os.path.join(PICS, "turned.jpg"), "rb").read()
    out, i = b[:2], 2
    while b[i] == 0xFF and b[i + 1] != 0xDA:
        n = struct.unpack(">H", b[i + 2:i + 4])[0]
        if b[i + 1] != 0xE1: out += b[i:i + 2 + n]
        i += 2 + n
    def ifd(v, at):
        t, data, end = struct.pack("<H", len(v)), b"", at + 2 + 12 * len(v) + 4
        for tag, kind, val in v:
            if kind == 2: val += b"\0"; n = len(val)
            else: n = 1
            raw = val if kind == 2 else struct.pack("<HH" if kind == 3 else "<I", *((val, 0) if kind == 3 else (val,)))
            if len(raw) > 4: t += struct.pack("<HHII", tag, kind, n, end + len(data)); data += raw + b"\0" * (len(raw) % 2)
            else: t += struct.pack("<HHI", tag, kind, n) + raw.ljust(4, b"\0")
        return t + b"\0\0\0\0" + data
    main = [(0x10F, 2, b"Leaf"), (0x110, 2, b"Leaf One")] if camera else []
    if turn: main.append((0x112, 3, turn))
    probe = ifd(main + [(0x8769, 4, 0)], 8); sub = 8 + len(probe)
    tiff = b"II*\0\x08\0\0\0" + ifd(main + [(0x8769, 4, sub)], 8) + ifd([(0x9003, 2, b"2025:03:14 09:26:53")], sub)
    e = b"Exif\0\0" + tiff
    return out[:2] + b"\xff\xe1" + struct.pack(">H", len(e) + 2) + e + out[2:] + b[i:]

# ---- one feature at a time ----
WALL = os.path.join(ROOT, "wall.bmp"); w0 = 64
open(WALL, "wb").write(struct.pack("<2sIHHI", b"BM", 54 + w0 * w0 * 4, 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, w0, -w0, 1, 32, 0, w0 * w0 * 4, 0, 0, 0, 0) + b"\x60\x50\x40\0" * w0 * w0)
FIRST = "version=4\nwords=no\nmakers=no\nstay=no\ncolls=own\ntoured=yes\n"
def age(p, days):
    """Written and made that long ago: what counts for Tide is when a file came, whichever is later."""
    n = int((time.time() - days * 86400 + 11644473600) * 1e7); f = W.FILETIME(n & 0xFFFFFFFF, n >> 32); k.CreateFileW.restype = C.c_void_p
    h = k.CreateFileW(p, 0x100, 7, None, 3, 0x02000000, None); k.SetFileTime(C.c_void_p(h), C.byref(f), C.byref(f), C.byref(f)); k.CloseHandle(C.c_void_p(h))
class T:
    def __init__(s, n):
        s.n, s.said, s.bad = n, [], 0; s.d = os.path.join(ROOT, f"f{n}"); s.l = f"{LETTER}:\\f{n}"; s.store = os.path.join(ROOT, f"store{n}"); os.makedirs(s.d); os.makedirs(s.store); s.first()
    def first(s, more="", base=FIRST): open(os.path.join(s.store, "tide.txt"), "w", encoding="utf8", newline="\n").write(base + more)
    def put(s, name, data=b"x", days=0):
        p = os.path.join(s.d, name); os.makedirs(os.path.dirname(p), exist_ok=True); open(p, "wb").write(data.encode() if isinstance(data, str) else data)
        if days: age(p, days)
        return p
    def big(s, name, size, days=0):
        p = s.put(name, b""); f = open(p, "r+b"); f.truncate(size); f.close(); age(p, days); return p
    def at(s, name): return os.path.join(s.d, name)
    def text(s, name): return open(s.at(name), encoding="utf8", errors="replace").read()
    def there(s): return sorted(os.path.relpath(os.path.join(d, f), s.d).replace("\\", "/") for d, _, v in os.walk(s.d) for f in v)
    def run(s, *a, live=False, size="1300x760@1", env={}, clip=False):
        e = dict(os.environ, TIDE_STORE=s.store, **{"TIDE_WORLD": f"{LETTER}:\\=Small=1=2" if live else "C:\\=System=90=400", **env})
        if live: e["TIDE_LIVE"] = "1"; a = ("ready", *a)
        if clip: CLIP.acquire()
        try: r = subprocess.run([EXE, "--still", size, WALL, *a], env=e, capture_output=True, timeout=80, creationflags=0x08000000); o = (r.stdout + r.stderr).decode("utf8", "replace")
        except subprocess.TimeoutExpired as x: o = (x.stdout or b"").decode("utf8", "replace") + "[DID NOT END]"
        finally:
            if clip: CLIP.release()
        c = os.path.join(s.store, "last-crash.txt")
        if os.path.exists(c): o += "\n[CRASHED] " + open(c, encoding="utf8").read(); os.remove(c); s.ok("no crash", False, o)
        return o
    def go(s, *a, **k): return s.run(f"go {s.d}", "wait 350", *a, **k)
    def ok(s, what, good, more=""):
        s.said.append(("ok   " if good else "BAD  ") + f"{s.n} {what}" + ("" if good else "\n       " + str(more)[:1500].replace("\n", "\n       "))); s.bad += not good
    def has(s, what, o, *w): s.ok(what, all(x in o for x in w), f"wanted {[x for x in w if x not in o]}\n{o}")
    def no(s, what, o, *w): s.ok(what, not any(x in o for x in w), f"did not want {[x for x in w if x in o]}\n{o}")
LIST = {}
def f(n): assert n not in LIST, f"two checks are called {n}"; return lambda g: LIST.__setitem__(n, g)
KEY = lambda *a: " ".join(a)
def names(o, last=True):
    v = re.findall(r"^names \[(.*)\]\r?$", o, re.M); return re.findall(r'"((?:[^"\\]|\\.)*)"', v[-1 if last else 0]) if v else ["no names: " + o]

@f(1)
def _(t):
    t.put("notes/plan.txt", "first line\nthe zanzibar contract is here\nlast\n"); t.put("notes/other.txt", "nothing to see\n"); t.put("notes/deep/code.py", "x = 'zanzibar'\n"); t.put("a.png", flat(9, 9) + b"zanzibar")
    o = t.run("type inside: zanzibar", "wait 1500", "names", "say x", live=True); v = names(o)
    t.ok("words inside files are found", "plan.txt" in v and "code.py" in v and "other.txt" not in v and "a.png" not in v, o)
    o = t.run("type inside: zanzibar", "wait 1500", "pick plan.txt", "wait 700", "looked", live=True); t.has("and shown at the place", o, "text 3 lines")
    o = t.run('type inside: "contract is"', "wait 1500", "names", live=True); t.ok("words in quotes", names(o) == ["plan.txt"], o)
    o = t.go("run inside", "wait 200", "type zanzibar", "wait 1500", "names", live=True); t.ok("a key begins it", "plan.txt" in names(o), o)
    o = t.run("type INSIDE: zanzibar", "wait 1500", "run keep-search", "wait 200", "say x", live=True); t.has("such a search can't be kept, however it is written", o, "can't be kept")
@f(2)
def _(t):
    t.big("sizetest one.bin", 3 << 20); t.big("sizetest two.bin", 40 << 20); t.big("sizetest three.bin", 900)
    for q, want in {"over 20 mb": ["sizetest two.bin"], "under 1 mb": ["sizetest three.bin"], "between 2 and 10 mb": ["sizetest one.bin"], "> 2mb": ["sizetest one.bin", "sizetest two.bin"]}.items(): o = t.run(f"type sizetest {q}", "wait 500", "names", live=True); t.ok(q, sorted(names(o)) == sorted(want), o)
@f(3)
def _(t):
    y, m = time.localtime().tm_year - 1, 3
    def when(y, m): return (time.time() - time.mktime((y, m, 15, 12, 0, 0, 0, 0, -1))) / 86400
    t.put("montest d.txt", days=when(y + 1, 3)); t.put("montest a.txt", days=when(y, 3)); t.put("montest b.txt", days=when(y - 1, 3)); t.put("montest c.txt", days=when(y, 7)); t.put(f"montest {y} plan.txt")
    o = t.run(f"type montest march {y}", "wait 500", "names", live=True); t.ok("a month of a year", names(o)[:1] == ["montest a.txt"] and "montest b.txt" not in names(o) and "montest c.txt" not in names(o), o)
    o = t.run(f"type montest {y}", "wait 500", "names", live=True); t.ok("a year is found by date and by name", {"montest a.txt", "montest c.txt", f"montest {y} plan.txt"} <= set(names(o)) and "montest b.txt" not in names(o), o)
    o = t.run("type montest march", "wait 500", "names", live=True); t.ok("a month of any year or the last one", "montest d.txt" in names(o) and "montest c.txt" not in names(o), o)
@f(4)
def _(t):
    t.put("bill final.txt"); t.put("bill draft.txt"); o = t.run("type bill -draft", "wait 500", "names", live=True); t.ok("a minus leaves out", names(o) == ["bill final.txt"], o)
@f(5)
def _(t):
    t.put("red big car.txt"); t.put("big red car.txt"); o = t.run('type "big red"', "wait 500", "names", live=True); t.ok("words in that order", names(o) == ["big red car.txt"], o)
@f(6)
def _(t):
    t.put("wildone.psdx"); t.put("wildtwo.psdx.txt"); t.put("wild1.zzq"); o = t.run("type *.psdx", "wait 500", "names", live=True); t.ok("a star", names(o) == ["wildone.psdx"], o)
    o = t.run("type wild?.zzq", "wait 500", "names", live=True); t.ok("a question mark", names(o) == ["wild1.zzq"], o)
@f(7)
def _(t):
    t.put("kaleidoscope.txt"); o = t.run("type kaliedoscope", "wait 700", "names", "say x", live=True); t.has("two letters swapped", o, '"kaleidoscope.txt"')
    o = t.run("type kaleidoscope", "wait 700", f"part {LETTER}:\\", "wait 700", "names", live=True); t.no("a drive that is taken away takes its answers along", o, "kaleidoscope.txt")
    t.put("kaliedoscope real.txt"); o = t.run("type kaliedoscope", "wait 700", "names", live=True); t.ok("what fits comes first", names(o)[0] == "kaliedoscope real.txt", o)
@f(8)
def _(t):
    os.makedirs(t.at("remembered thing")); o = t.run("type remembered", "wait 500", "key 0D", "wait 300", "key alt+24", "key ctrl+4C", "wait 200", "hot Seek", "press Seek", "wait 500", "say x", "set rows 35", live=True); t.has("offered in the empty bar", o, 'hot Seek("remembered")', '"remembered thing"')
    o = t.run("set remember no", "run asked", "panel"); s = open(os.path.join(t.store, "tide.txt"), encoding="utf8").read(); t.no("nothing is kept when remembering is off", o + s, "remembered")
@f(9)
def _(t):
    t.put("keepsearch a.txt"); o = t.run("type keepsearch", "wait 400", "key ctrl+53", "panel", "type  mine", "key 0D", "wait 500", "names", "colls", live=True); t.ok("it is a collection with the finds", "keepsearch a.txt" in names(o), o)
    t.put("keepsearch b.txt"); i = re.search(r"coll (own\d+)", o); o = t.run(f"place {i and i[1]}", "wait 600", "names", live=True); t.ok("and stays up to date", sorted(names(o)) == ["keepsearch a.txt", "keepsearch b.txt"], o)
@f(10)
def _(t):
    t.put("sorttest a.txt", b"x" * 10, days=1); t.put("sorttest b.txt", b"x" * 5000, days=30); t.put("sorttest c.txt", b"x" * 300, days=2)
    o = t.run("type sorttest", "wait 500", "view 2", "wait 200", "press Order(Largest", "wait 400", "names", "press Order(Newest", "wait 400", "names", "press Order(Name", "wait 400", "names", live=True); v = re.findall(r"^names .*$", o, re.M)
    t.ok("by size", len(v) == 3 and v[0].index(" b.txt") < v[0].index(" c.txt") < v[0].index(" a.txt"), o); t.ok("by date", len(v) == 3 and v[1].index(" a.txt") < v[1].index(" c.txt") < v[1].index(" b.txt"), o); t.ok("by name", len(v) == 3 and v[2].index(" a.txt") < v[2].index(" b.txt"), o)
@f(11)
def _(t):
    t.put("quiet/leftout one.txt"); t.put("loud/leftout two.txt"); o = t.run(f"go {t.l}", "wait 300", "pick quiet", "run skip", "wait 200", "type leftout", "wait 500", "names", live=True); t.ok("a folder left out", names(o) == ["leftout two.txt"], o)
    o = t.run(f"go {t.l}\\quiet", "wait 300", "names", "setup search", "wait 200", "hot Unskip", "press Unskip", "wait 200", "key 1B", "type leftout", "wait 500", "names", live=True); t.ok("it still opens", "leftout one.txt" in names(o, False), o); t.ok("and comes back from the settings", len(names(o)) == 2, o)
@f(13)
def _(t):
    t.put("tone.wav", sound(6)); t.put("z.txt", "words")
    o = t.go("pick tone.wav", "wait 1200", "looked", "run play", "wait 1800", "looked", "run play", "wait 300", "looked", "pick z.txt", "wait 400", "looked"); v = re.findall(r"^looked (.*?)\r?$", o, re.M)
    t.ok("nothing plays by itself", len(v) == 4 and ("None" in v[0] or "true, false" in v[0]), o);
    # Without a speaker it can't, and then it has to stay still.
    deaf = not C.windll.winmm.waveOutGetNumDevs()
    t.ok("it plays", len(v) == 4 and ("(false, false" in v[2] if deaf else "(true, true" in v[1] and not re.search(r"true, 0,", v[1])), o); t.ok("it pauses", len(v) == 4 and (", false" in v[2] if deaf else "(true, false" in v[2]), o); t.ok("and stops with another file", len(v) == 4 and v[3].startswith("text"), o)
    o = t.go("pick tone.wav", "wait 700", "run play", "wait 900", "hot Cmd(\"play", "hot Slide(\"@seek", "hot Slide(\"loud"); t.ok("a button, a slider and the volume", o.count("hot ") >= 3, o)
@f(14)
def _(t):
    t.put("doc.pdf", pdf(5)); o = t.go("pick doc.pdf", "wait 1200", "looked", "press Cmd(\"page-next", "wait 300", "looked", "key 22", "wait 300", "looked", "key 21", "looked", "hot Cmd(\"page"); v = re.findall(r"pdf page (\d) of 5", o); t.ok("pages turn", v[:2] == ["1", "2"], o); t.ok("by key as well", len(v) == 4 and v[2] == "3" and v[3] == "2", o)
@f(15)
def _(t):
    t.put("box.zip", pack({"in/one.txt": "one", "two.txt": "two"})); o = t.go("pick box.zip", "wait 700", "looked", "hot Peek", "press Peek(Dir", "wait 200", "press Peek(Row", "wait 200", "hot Peek", "hot Do", "hot Cmd"); t.has("what is in it", o, "pack [", "two.txt"); t.ok("nothing is unpacked by looking", t.there() == ["box.zip"], t.there())
@f(16)
def _(t):
    t.put("a.py", "# a note\ndef f(x):\n    return 'text' + str(12)\n"); t.put("big.js", "const a = 'b'; // c\n" * 19000); o = t.go("pick a.py", "wait 500", "looked"); t.has("colours", o, "3 coloured"); o = t.go("pick big.js", "wait 1200", "looked", "time"); m = re.search(r"([\d.]+) ms a frame", o); t.ok("a large file stays quick", bool(m) and float(m[1]) < 40, o)
@f(17)
def _(t):
    t.put("n.md", "# Big\n\nSome *words* and [a link](https://example.org).\n\n- one\n- [x] two\n\n```\ncode\n```\n![x](http://example.org/a.png)\n"); o = t.go("pick n.md", "wait 500", "looked", "preview", "run plain", "wait 300", "preview"); v = re.findall(r"^preview (.*)$", o, re.M); t.ok("set out nicely, and plain", len(v) == 2 and "# Big" not in v[0] and "Big" in v[0] and "# Big" in v[1], o)
@f(18)
def _(t):
    t.put("a.csv", "Name;Price\nLamp;42\nChair;7\n"); t.put("b.xlsx", sheet()); o = t.go("pick a.csv", "wait 500", "looked", "pick b.xlsx", "wait 600", "looked"); t.has("CSV and Excel", o, "table Some((3", "table Some((2", "Costs")
@f(19)
def _(t):
    t.put("moves.gif", open(os.path.join(PICS, "moves.gif"), "rb").read()); o = t.go("pick moves.gif", "wait 600", "looked"); t.has("it moves", o, "moving "); a, b, c = (t.at(f"../m{i}.bmp") for i in "123"); t.go("pick moves.gif", "wait 700", f"shot {a}", *["wait 130", f"shot {b}"] * 1); t.go("set feel none", "set glow no", "pick moves.gif", "wait 700", f"shot {b}", "wait 330", f"shot {c}"); t.ok("and stands still when movement is off", open(b, "rb").read() == open(c, "rb").read())
@f(21)
def _(t):
    t.put("a.txt", "one cat\ntwo Cats\nno dog\ncat again\n"); o = t.go("pick a.txt", "wait 400", "run big", "wait 300", "key ctrl+46", "wait 100", "type cat", "wait 300", "looked", "key 0D", "wait 100", "looked"); v = re.findall(r"found (\d+) at (\d+)", o); t.ok("all marked, Enter goes on", len(v) == 2 and v[0][0] == "3" and v[0][1] != v[1][1], o)
@f(22)
def _(t):
    t.put("a.txt", "alpha beta gamma\nsecond line\n"); o = t.go("pick a.txt", "wait 400", "hot Peek(Text", "inside")
    m = re.search(r"inside (\d+),(\d+) (\d+)x(\d+)", o); x, y = (int(m[1]), int(m[2])) if m else (0, 0)
    o = t.go("pick a.txt", "wait 400", *[z for dy in range(8, 60, 8) for z in (f"double {x + 24},{y + dy}", "looked")]); w = re.findall(r'chosen Some\("([^"]*)"\)', o); t.ok("two clicks choose a word", any(q in ("alpha", "beta") for q in w), o)
    o = t.go("pick a.txt", "wait 400", f"drag {x + 14},{y + 10} {x + 260},{y + 60}", "looked", "key ctrl+43", "clip", clip=True); t.ok("drag and copy", bool(re.search(r'clip Some\("[^"]*(alpha|beta|second)', o)), o)
@f(23)
def _(t):
    t.put("a.txt", "The quick brown fox jumps over the lazy dog\n" * 3); s = t.at("shot.bmp"); t.go("set print 200", "pick a.txt", "wait 500", f"shot {s}", size="1300x700@1.5")
    o = t.go("pick shot.bmp", "wait 700", "hot Cmd(\"picture-words", "run picture-words", "wait 5000", "say x", "clip", clip=True); t.has("the words of a picture", o, "quick brown fox"); t.has("one button", o, "hot Cmd(\"picture-words")
@f(24)
def _(t):
    t.put("a.png", scene()); o = t.go("pick a.png", "wait 500", "hot Cmd(\"copy-picture", "run copy-picture", "wait 1200", "say x", "clip", clip=True); t.has("the picture itself", o, "picture true", "hot Cmd(\"copy-picture")
@f(25)
def _(t):
    t.put("a.jpg", photo()); t.put("b.png", scene()); o = t.go("pick a.jpg", "wait 1500", "looked", "pick b.png", "wait 1500", "looked"); t.has("camera and date", o, "Leaf One", "120")
@f(28)
def _(t):
    p = t.put("a.jpg", photo()); was = open(p, "rb").read(); o = t.go("pick a.jpg", "wait 400", "run turn-right", "done", "wait 400", "say x"); now = open(p, "rb").read(); t.ok("turned", now != was, o)
    i = was.rindex(b"\xff\xda"); t.ok("the picture itself is not written anew", now[-(len(was) - i):] == was[i:], f"{len(was)} {len(now)}")
    p2 = t.put("b.jpg", photo()); o = t.go("pick b.jpg", "wait 400", "run turn-right", "done", "key ctrl+5A", "done", "wait 300", "say x"); o += t.go("pick b.jpg", "wait 500", "looked"); now = open(p2, "rb").read(); t.ok("and undone", now[-(len(was) - i):] == was[i:] and "turned: 1," in o, o)
@f(30)
def _(t):
    for n in "abc": os.makedirs(t.at(n))
    o = t.run(*[x for n in "abc" for x in (f"go {t.at(n)}", "wait 200")], "key alt+28", "wait 100", "panel", "key 28", "key 0D", "wait 200", "say x"); t.has("a list of where one was", o, "Back to"); t.has("several steps at once", o, f"x: {t.at('a')} |")
@f(31)
def _(t):
    for n in ("left", "right"): os.makedirs(t.at(n))
    o = t.run(f"go {t.at('left')}", "wait 300", "hot Beside", "press Beside", "wait 400", "panel", "type rig", "key 0D", "wait 300", "say x"); t.has("the folders beside it", o, "right", f"x: {t.at('right')} |")
@f(32)
def _(t):
    for n in ("one", "two"): os.makedirs(t.at(n))
    t.run(f"go {t.at('one')}", "wait 300", f"go {t.at('two')}", "wait 300", "set rows 35"); os.rmdir(t.at("one")); o = t.run("key ctrl+shift+52", "wait 200", "panel", env={"TIDE_WORLD": os.path.splitdrive(t.d)[0] + "\\=Here=90=400"}); t.has("recent folders", o, "two"); t.no("without one that is gone", o, "one (")
@f(33)
def _(t):
    for n in ("p1", "p2", "p3"): os.makedirs(t.at(n))
    t.first("".join(f"pin={t.at(n)}\n" for n in ("p1", "p2", "p3"))); o = t.run("wait 200", "hot Go(Dir", "hot Take", "hot Reach"); v = re.findall(r'hot \w+\(.*?p([123])"\).*? (\d+),(\d+)\r?$', o, re.M)
    if len(v) < 3: return t.ok("pins are in the side bar", False, o)
    a, c = v[0], v[2]; o = t.run("wait 200", f"drag {a[1]},{a[2]} {c[1]},{int(c[2]) + 10}", "wait 200", "hot Go(Dir"); w = re.findall(r"p([123])\"\)", o); s = open(os.path.join(t.store, "tide.txt"), encoding="utf8").read(); t.ok("pins move", w[:3] == ["2", "3", "1"] and s.index("p2") < s.index("p1"), o + s)
@f(34)
def _(t):
    os.makedirs(t.at("ugly_name")); t.first(f"pin={t.at('ugly_name')}\n"); o = t.run("wait 200", "hot Go(Dir"); m = re.search(r"(\d+),(\d+)\r?$", o.strip().splitlines()[0]) if "hot " in o else None
    if not m: return t.ok("the pin is there", False, o)
    o = t.run("wait 200", f"right {m[1]},{m[2]}", "wait 100", "panel", "choose Another name here", "panel", "type Nice name", "key 0D", "wait 200", "hot Go(Dir"); t.has("another name", o, '"Nice name"'); t.ok("the folder keeps its own", os.path.isdir(t.at("ugly_name")))
@f(36)
def _(t):
    for n in ("p1", "p2"): os.makedirs(t.at(n))
    t.first("".join(f"pin={t.at(n)}\n" for n in ("p1", "p2"))); o = t.run("wait 100", "key alt+32", "wait 200", "say x"); t.has("Alt+2", o, f"x: {t.at('p2')} |")
@f(37)
def _(t):
    os.makedirs(t.at("aa/bb/cc")); t.put("aa/bb/cc/x.txt"); t.first("parts=tree\n"); o = t.run(f"go {t.l}\\aa\\bb", "wait 1200", "hot Branch", "hot Go(Dir", live=True); t.has("the tree is open where one is", o, "\\\\aa\\\\bb\""); t.ok("folders can be opened", "hot Branch" in o, o)
@f(38)
def _(t):
    o = t.go("key ctrl+shift+50", "wait 100", "panel", "type undo", "panel", "key 1B", "key ctrl+shift+50", "type new fold", "key 0D", "done"); t.has("finds things to do, with their keys", o, "Undo (Ctrl+Z)"); t.ok("and does them", os.path.isdir(t.at("New folder")), o)
@f(39)
def _(t):
    n = "a very long name that can never fit into the narrow list of a small window because it goes on and on and on and on.txt"; t.put(n); t.put("ok.txt"); s = t.at("..\\tip%d.bmp"); o = t.go("wait 200", "hot Item(0)", size="700x500@1"); m = re.search(r"(\d+),(\d+)\r?$", o.strip()); a, b = s % 1, s % 2
    t.go(f"over {m[1]},{m[2]}", "wait 60", f"shot {a}", "wait 1500", f"shot {b}", size="700x500@1"); t.ok("the whole name shows after a while", open(a, "rb").read() != open(b, "rb").read())
@f(40)
def _(t):
    o = t.go("hot Views"); m = re.search(r"(\d+),(\d+)\r?$", o.strip()); a, b = t.at("..\\h1.bmp"), t.at("..\\h2.bmp"); t.go(f"over {m[1]},{m[2]}", "wait 60", f"shot {a}", "wait 1500", f"shot {b}"); t.ok("a hint on a button", open(a, "rb").read() != open(b, "rb").read())
    o = t.go("pick x", "hot "); bad = [l for l in o.splitlines() if l.startswith("hot ") and re.match(r'hot .* "" (Button|Switch|Slider)', l) and not l.startswith(("hot Nothing", "hot Grip", "hot Pan", "hot Drag"))]; t.ok("every button has a name", not bad, "\n".join(bad))
@f(41)
def _(t):
    t.put("many.zip", pack({"one.txt": "1", "two.txt": "2"})); t.put("single.zip", pack({"alone.txt": "a"})); t.put("evil.zip", pack({"../../out.txt": "x", "good.txt": "g"})); o = t.go("pick many.zip", "key ctrl+55", "done", "wait 200", "say x", "pick single.zip", "key ctrl+55", "done", "pick evil.zip", "key ctrl+55", "done", "wait 200", "say y")
    v = t.there(); t.ok("several things get a folder", "many/one.txt" in v and "many/two.txt" in v, (v, o)); t.ok("one thing stands alone", "alone.txt" in v, (v, o)); t.ok("nothing gets out", not os.path.exists(os.path.join(ROOT, "out.txt")) and not os.path.exists(os.path.join(os.path.dirname(ROOT), "out.txt")), v)
    o = t.go("pick many.zip", "key ctrl+55", "done", "key ctrl+5A", "done", "say x"); t.ok("undo", "many (2)/one.txt" not in t.there() and "many/one.txt" in t.there(), (t.there(), o))
@f(42)
def _(t):
    t.put("a.txt", "A"); t.put("sub/b.txt", "B"); o = t.go("key ctrl+41", "key ctrl+shift+4B", "panel", "type packed", "key 0D", "done", "wait 200", "say x"); p = t.at("packed.zip"); t.ok("one zip with both", os.path.exists(p) and sorted(n for n in zipfile.ZipFile(p).namelist() if not n.endswith("/")) == ["a.txt", "sub/b.txt"], (t.there(), o))
@f(43)
def _(t):
    t.put("a.txt"); t.put("b.txt"); t.put("c.txt"); o = t.go("pick a.txt", "ctrl b.txt", "key ctrl+shift+47", "done", "wait 200", "type Together", "key 0D", "done", "say x"); t.ok("they are in it", t.there() == ["Together/a.txt", "Together/b.txt", "c.txt"], (t.there(), o))
@f(44)
def _(t):
    t.put("a.txt", "A"); o = t.go("pick a.txt", "key ctrl+shift+44", "done", "wait 200", "say x"); t.ok("a second one", t.there() == ["a (2).txt", "a.txt"], (t.there(), o)); t.has("which is selected", o, 'sel ["a (2).txt"]')
@f(45)
def _(t):
    o = t.go("key ctrl+alt+4E", "done", "wait 200", "type list", "key 0D", "done", "say x"); t.ok("a text file with that name", t.there() == ["list.txt"], (t.there(), o))
@f(46)
def _(t):
    t.put("a.txt"); t.put("b.txt"); os.makedirs(t.at("target spot")); t.first(f"recent={t.at('target spot')}\n"); o = t.go("pick a.txt", "key ctrl+4D", "wait 300", "panel", "type target", "wait 300", "key 0D", "done", "pick b.txt", "key ctrl+shift+4D", "wait 200", "type target", "wait 300", "key 0D", "done", "say x"); t.ok("moved and copied", t.there() == ["b.txt", "target spot/a.txt", "target spot/b.txt"], (t.there(), o))
@f(47)
def _(t):
    t.put("a.txt"); o = t.go("pick a.txt", "key 71", "key ctrl+41", "type b.txt", "key 0D", "done", "key ctrl+5A", "done", "key ctrl+59", "done", "say x"); t.ok("done again", t.there() == ["b.txt"], (t.there(), o))
    o = t.go("pick b.txt", "key 71", "key ctrl+41", "type c.txt", "key 0D", "done", "key ctrl+5A", "done", "key ctrl+shift+4E", "done", "key 1B", "key ctrl+59", "done", "say x"); t.ok("not after something new", "b.txt" in t.there(), (t.there(), o))
@f(48)
def _(t):
    t.put("a.txt"); o = t.go("pick a.txt", "key 71", "key ctrl+41", "type b.txt", "key 0D", "done", "wait 200", "key ctrl+shift+4E", "done", "key 1B", "wait 200", "pick b.txt", "key ctrl+shift+44", "done", "key ctrl+alt+5A", "wait 100", "panel", "key 28", "key 28", "key 0D", "panel", "key 0D", "done", "done", "done", "wait 300", "say x"); t.has("in plain words, with a warning", o, "newer things are undone first"); t.ok("back to the first step", t.there() == ["a.txt"] and not os.path.exists(t.at("New folder")), (t.there(), os.listdir(t.d), o))
@f(49)
def _(t):
    for n in "abc": t.put(n + ".txt", n)
    o = t.go("pick a.txt", "key 71", "type 1", "key 09", "done", "wait 200", "type 2", "key 0D", "done", "say x"); t.ok("Tab goes to the next", t.there() == ["1.txt", "2.txt", "c.txt"], (t.there(), o))
@f(51)
def _(t):
    t.put("a.txt", days=400); t.put("b.txt", days=400); y = time.strftime("%Y-%m-%d", time.localtime(time.time() - 400 * 86400)); o = t.go("key ctrl+41", "key 71", "wait 200", "hot BatchPick", "type {date} {n}", "wait 300", "key 0D", "done", "say x"); v = os.listdir(t.d); t.ok("dates in names", len(v) == 2 and all(x.startswith(y) for x in v), (v, o))
@f(52)
def _(t):
    t.put("a.png", flat(800, 400)); o = t.go("pick a.png", "run convert", "wait 100", "panel", "press Panel(Pick(0, 5", "press Panel(Pick(1, 1", "panel", "key 0D", "wait 1500", "done", "say x"); v = t.there(); t.ok("a new file, the old one stays", len(v) == 2 and "a.png" in v and any(x.endswith(".jpg") for x in v), (v, o))
    b = open(t.at(next(x for x in v if x != "a.png")), "rb").read() if len(v) == 2 else b""; i = max(b.find(b"\xff\xc0"), b.find(b"\xff\xc2")); t.ok("as large as asked", i > 0 and struct.unpack(">HH", b[i + 5:i + 9]) == (320, 640), len(b))
@f(53)
def _(t):
    p = t.put("held.txt"); h = subprocess.Popen([sys.executable, "-c", f"import time;f=open({p!r},'a');print('open',flush=True);time.sleep(20)"], creationflags=0x08000000, stdout=subprocess.PIPE); h.stdout.readline(); o = t.go("pick held.txt", "run who", "wait 1500", "panel", "hot Panel"); h.kill(); t.has("who holds it", o, "locked Some(1)")
    o = t.go("pick held.txt", "run who", "wait 1500", "panel"); t.has("and that nobody does", o, "locked Some(0)")
@f(56)
def _(t):
    t.big("src/huge.bin", 3 << 30); os.makedirs(t.at("to")); o = t.run(f"go {t.at('to')}", "wait 200", f"put {t.at('src')}\\huge.bin|{t.at('to')}", *["wait 40", "hot Flow"] * 25, "press Flow(", "wait 100", "done", "say x"); 
    # Some drives copy any size in no time. Then there is nothing to show.
    def at_once(): s = time.time(); shutil.copy2(t.at("src/huge.bin"), t.at("again.bin")); os.remove(t.at("again.bin")); return time.time() - s < 1
    t.ok("a bar with buttons", "hot Flow" in o or "copied to to" in o and at_once(), o[-1500:])
    for n in ("src/huge.bin", "to/huge.bin"):
        if os.path.exists(t.at(n)): os.remove(t.at(n))
@f(57)
def _(t):
    o = t.go("run empty-bin", "wait 2500", "panel", "key 1B", "panel", "say x"); t.ok("asked first, with how much it is", ("This can't be undone" in o and "Empty the Recycle Bin?" in o) or "is empty" in o, o)
@f(58)
def _(t):
    n = f"tide check {os.getpid()}.txt"; t.put(n, "back"); o = t.go(f"pick {n}", "key 2E", "done", "place home", "run bin", "wait 2500", f"pick {n}", "wait 400", "say x", "hot Cmd(\"put-back", "run put-back", "wait 1500"); t.has("it is in the Recycle Bin", o, f'"{n}"'); t.ok("and back again", t.there() == [n] and t.text(n) == "back", (t.there(), o))
@f(59)
def _(t):
    for n in "abc": t.put(n + ".txt")
    o = t.go("set first no", "view 2", "press Order(Name", "wait 200", "names", "press Order(Name", "wait 200", "names"); v = re.findall(r"^names .*$", o, re.M); t.ok("turned around", len(v) == 2 and v[0] != v[1], o)
@f(60)
def _(t):
    t.put("a.txt"); t.put("b.png", scene()); t.put("c.txt", b"x" * 3000000); o = t.go("run groups", "panel", "key 28", "key 28", "key 0D", "wait 200", "hot Fold", "press Fold(", "wait 300", "hot Item"); t.ok("headings by kind", "hot Fold" in o and o.count("hot Fold") >= 2, o); t.ok("which fold", o.count("hot Item") < 3, o)
@f(61)
def _(t):
    t.put("sub/deep/a.bin", b"x" * 300000); t.put("other/b.bin", b"x" * 5000); a, b = t.at("../s1.bmp"), t.at("../s2.bmp"); t.run(f"go {t.l}", "view 2", "wait 900", f"shot {a}", "set sums yes", "wait 900", f"shot {b}", live=True); t.ok("sizes on folders", open(a, "rb").read() != open(b, "rb").read())
    o = t.run(f"go {t.l}", "view 2", "set sums yes", "wait 900", "press Order(Largest", "wait 500", "names", live=True); t.ok("and sorting by them", names(o)[:2] == ["sub", "other"], o)
@f(63)
def _(t):
    t.put("a.txt"); os.makedirs(t.at("in")); o = t.go("view 2", "wait 200", "hot Order", "run columns", "wait 100", "panel", "type ending", "key 0D", "key 1B", "wait 200", "hot Order", f"go {t.at('in')}", "wait 300", "hot Order", f"go {t.d}", "wait 300", "hot Order"); t.has("the columns can be chosen", o, "list columns"); s = open(os.path.join(t.store, "tide.txt"), encoding="utf8").read(); t.ok("and are kept for that folder", "cols" in s or "end" in s, s + o)
@f(64)
def _(t):
    p = t.put("tagme colour.txt"); t.put("tagme plain.txt"); o = t.run(f"go {t.l}", "wait 300", "pick tagme colour.txt", "key ctrl+shift+4C", "panel", "type blue", "key 0D", "key 1B", "key ctrl+shift+4C", "type Family", "key 0D", "key 1B", "wait 200", "pick tagme colour.txt", "key 71", "type tagme new", "key 0D", "done", "wait 300", live=True)
    o += t.run("type tag:blue", "wait 600", "names", live=True); t.ok("still there with another name", names(o) == ["tagme new.txt"], o); o = t.run("type tagme tag:family", "wait 600", "names", live=True); t.ok("several, found by name", names(o) == ["tagme new.txt"], o)
    o = t.run(f"go {t.l}", "wait 300", f"move {t.l}\\tagme new.txt|{t.l}\\far", "done", live=True) if os.makedirs(t.at("far")) is None else ""; o = t.run("type tag:blue", "wait 600", "names", live=True); t.ok("and in another folder", names(o) == ["tagme new.txt"], o)
@f(65)
def _(t):
    t.put("s.txt"); t.put("n.txt"); o = t.go("pick s.txt", "key ctrl+42", "wait 200", "run starred", "wait 500", "names"); t.ok("a place with what has a star", names(o) == ["s.txt"], o)
@f(69)
def _(t):
    t.put("a.txt"); t.put("b.txt"); a, b, c = (t.at(f"../x{i}.bmp") for i in "123"); o = t.go("wait 300", "pick a.txt", "wait 500", f"shot {a}", "key ctrl+58", "cuts", "wait 9000", f"shot {b}", "pick b.txt", "key ctrl+43", "cuts", clip=True); v = re.findall(r"^cuts (.*)$", o, re.M); t.ok("faded until something else is copied", len(v) == 2 and "a.txt" in v[0] and "a.txt" not in v[1], o); t.ok("and it shows", open(a, "rb").read() != open(b, "rb").read())
@f(70)
def _(t):
    t.big("old large.bin", 60 << 20, 900); t.big("new large.bin", 60 << 20); t.big("old small.bin", 1 << 20, 900); o = t.run("set large 50", "set months 12", "run large-old", "wait 1500", "names", live=True); t.ok("large and old only", [x for x in names(o) if x.startswith(("old", "new"))] == ["old large.bin"], o)
@f(73)
def _(t):
    t.put("dl/a.jpg", photo()); t.put("dl/b.pdf", pdf(1)); t.put("dl/c.zip", pack({"a": "b"})); t.put("dl/half.pdf", b""); t.put("dl/half.pdf.part"); t.first(f"coll=downloads|all|no|0|Downloads\nfrom=7fc9b8|{t.at('dl')}\n"); o = t.run(f"go {t.at('dl')}", "wait 300", "run sort-downloads", "wait 600", "panel", "key 0D", "done", "wait 200", "say x"); v = t.there(); t.has("shown first", o, "plan "); t.ok("in folders by kind", len(v) == 5 and all((x.count("/") == 2) != ("half" in x) for x in v), (v, o))
    o = t.run(f"go {t.at('dl')}", "wait 200", "say x")
@f(77)
def _(t):
    t.put("a.txt"); t.put("b.txt"); t.go("key ctrl+41", "key ctrl+44", "wait 300"); os.remove(t.at("b.txt")); o = t.run("wait 600", "hot StashDrop"); t.ok("there again, without what is gone", o.count("hot StashDrop") == 1, o)
@f(79)
def _(t):
    t.put("a.txt", "A"); os.makedirs(t.at("to")); o = t.go("pick a.txt", "key ctrl+44", f"go {t.at('to')}", "wait 300", "hot StashHere", "press StashHere(false", "done", "wait 200"); t.ok("copied here", "to/a.txt" in t.there() and "a.txt" in t.there(), (t.there(), o)); t.ok("two buttons", o.count("hot StashHere") == 2, o)
@f(80)
def _(t):
    t.put("a.txt"); t.put("b.txt"); o = t.go("key ctrl+41", "key ctrl+44", "wait 200", "press StashDrop(0", "wait 200", "hot StashDrop"); t.ok("one leaves the stash, the file stays", o.count("hot StashDrop") == 1 and len(t.there()) == 2, o)
@f(81)
def _(t):
    t.put("src/main.py"); t.put("node_modules/x/y.js"); t.put("read.md"); o = t.go("run copy-tree", "panel", "key 23", "key 28", "key 28", "key 28", "key 28", "key 0D", "wait 800", "clip", "say x", clip=True); t.has("the layout", o, "src", "main.py", "read.md"); t.no("without the noise", o.split("clip ")[-1], "y.js")
@f(82)
def _(t):
    t.put("a.txt", "AAA"); t.put("b.txt", "BBB"); t.put("c.png", scene()); o = t.go("pick a.txt", "ctrl b.txt", "ctrl c.png", "key ctrl+alt+43", "wait 800", "clip", "say x", clip=True); t.has("both with their paths", o, "AAA", "BBB", "a.txt"); t.has("and what was left out", o, "1 left out")
@f(83)
def _(t):
    t.put("a b.txt"); o = t.go("pick a b.txt", "run copy-linux", "clip", "set linux short", "run copy-linux", "clip", clip=True); d = t.d[0].lower(); t.ok("both ways of writing it", f"/mnt/{d}/" in o and re.search(rf"clip Some\(\"'?/{d}/", o) and "a b.txt" in o, o)
@f(84)
def _(t):
    def git(*a): return subprocess.run(["git", "-C", t.d, "-c", "user.name=x", "-c", "user.email=x@example.org", *a], capture_output=True, creationflags=0x08000000)
    t.put("same.txt"); t.put("old.txt"); git("init", "-q"); git("add", "."); git("commit", "-qm", "x"); t.put("old.txt", "changed"); t.put("new.txt"); a, b = t.at("../g1.bmp"), t.at("../g2.bmp"); o = t.go("wait 900", f"shot {a}", "set git yes", "wait 2500", f"shot {b}", "hot Item"); t.ok("marks on changed files", open(a, "rb").read() != open(b, "rb").read(), o)
@f(85)
def _(t):
    o = t.run("run agents", "say x"); t.has("behind its switch", o, "Switch on"); o = t.run("set makers yes", "run agents", "wait 2500", "say x"); t.has("a place of its own", o, "x: Agents")
@f(87)
def _(t):
    a, b = t.at("../l1.bmp"), t.at("../l2.bmp"); t.run("set auto yes", "wait 200", f"shot {a}", env={"TIDE_LIGHT": "1"}); t.run("wait 200", f"shot {b}", env={"TIDE_LIGHT": "0"}); m = lambda p: sum(open(p, "rb").read()[54::997]); t.ok("light by day, dark by night", m(a) > m(b) * 1.3, (m(a), m(b)))
@f(88)
def _(t):
    a, b = t.at("../o1.bmp"), t.at("../o2.bmp"); o = t.run("setup look", "set look own", "wait 200", "hot Slide(\"@own", f"shot {a}", "set @own00 240", "set @own01 40", "wait 200", "get own", f"shot {b}"); t.ok("own colours, seen at once", o.count("hot Slide") == 9 and open(a, "rb").read() != open(b, "rb").read(), o)
    o = t.run("setup look", "wait 100", "run name-look", "panel", "type Evening", "key 0D", "wait 200", "hot Set(\"own", size="1300x2600@1"); t.has("kept under a name", o, "Evening")
@f(89)
def _(t):
    a, b = t.at("../f1.bmp"), t.at("../f2.bmp"); o = t.run("setup look", "wait 200", f"shot {a}", "run font", "wait 400", "panel", "type georgia", "key 0D", "wait 300", "get font", f"shot {b}", "key 1B"); t.has("another font", o, "font=Georgia"); t.ok("and it shows", open(a, "rb").read() != open(b, "rb").read())
@f(90)
def _(t):
    t.put("a.txt"); o = t.run("setup home", "wait 200", "hot Raise(\"blocks", "hot Flip(\"blocks", "press Flip(\"blocks\", \"shots", "press Raise(\"blocks\", \"clear", "get blocks"); t.has("hidden and in another order", o, "blocks=landed,clear,downloads")
@f(91)
def _(t):
    o = t.run("setup home", "wait 200", "press Flip(\"parts\", \"tree", "press Flip(\"parts\", \"drives", "get parts"); t.ok("parts of the side bar", "tree" in o and "drives" not in o.split("parts=")[-1], o)
@f(92)
def _(t):
    p = t.at("copy.txt"); t.first("ask=secret words\nasked=secret words\n"); t.run("set rows 44", "set look glass", f"backup {p}"); t.no("without what was searched", t.text("copy.txt"), "secret"); t.first(); o = t.run(f"restore {p}", "wait 100", "panel", "get rows", "key 0D", "wait 100", "get rows", "get look"); t.ok("a look at the changes first", "rows=34" in o and "rows=44" in o and "look=glass" in o and "panel plan" in o, o)
@f(93)
def _(t):
    t.put("a.txt"); o = t.go("setup keys", "wait 200", "press Bind(\"star", "key ctrl+44", "wait 200", "panel", "say x", "key 0D", "key 1B", "wait 300", "pick a.txt", "wait 100", "key ctrl+44", "wait 100", "run starred", "wait 400", "names", size="1300x5200@1"); t.ok("a key of one's own", names(o) == ["a.txt"], o); s = open(os.path.join(t.store, "tide.txt"), encoding="utf8").read(); t.ok("and it is kept", "star" in s and "Ctrl+D" in s, s)
@f(97)
def _(t):
    a, b = t.at("../k1.bmp"), t.at("../k2.bmp"); t.run("wait 100", f"shot {a}"); t.run("wait 100", f"shot {b}", env={"TIDE_CONTRAST": "1"}); t.ok("the colours of Windows", open(a, "rb").read() != open(b, "rb").read())
@f(98)
def _(t):
    t.put("a.txt"); o = t.go("pick a.txt", "wait 300", *["key 09", "focus"] * 45); v = re.findall(r"focus Some\(\(\"(.*?)\", ", o); t.ok("Tab goes to all buttons and round again", len(set(v)) >= 12 and any(v.count(x) > 1 for x in v), (len(set(v)), o[:1500]))
@f(96)
def _(t):
    # What a real program for it hears is in check-reader.py.
    for d in ("one/inner", "two/other"): os.makedirs(t.at(d))
    o = t.run(f"go {t.at('one')}", "wait 900", "reader"); t.has("files, buttons and where the keyboard is are read out", o, '"inner, Folder', 'Button "Back', "reads * ")
    o = t.run(f"go {t.at('one')}", "wait 900", f"late inner | {t.at('two')}", "wait 300", "say x"); t.ok("a wish that comes too late opens nothing else", "late None Dir" in o and '["other"]' in o, o)
    o = t.run(f"go {t.at('one')}", "wait 900", f"late inner | {t.at('one')}", "wait 300", "say x"); t.has("one that comes in time does", o, "inner |")
@f(99)
def _(t):
    a = t.run("set lang de", "wait 100", "hot Setup", "setup look", "wait 200", "hot Setup"); t.ok("in German", "Einstellungen" in a, a)
@f(100)
def _(t):
    o = t.run("run tour", "panel", *["key 0D", "panel"] * 5, "run tour", "key 1B", "panel", "get toured"); t.ok("five steps and out", [x for x in re.findall(r"panel (.*?)\r?$", o, re.M)] == [f"tour {i}" for i in range(5)] + ["none", "none"], o)

# A disk that sleeps takes seconds to answer the first question about its bin.
for c in "CDEFGHIJKLMNOPQRSTUVWXYZ": os.path.exists(c + ":\\$Recycle.Bin")
@f(125)
def _(t):
    t.put("in/n.md", "[a](more.txt)"); t.put("in/more.txt"); t.put("up.txt"); go = (f"go {t.at('in')}", "wait 350", "pick n.md", "wait 500")
    o = t.run(*go, "link more.txt", "wait 400", "say x"); t.has("a link in a note shows the file beside it", o, 'sel ["more.txt"]')
    o = t.run(*go, "link ../up.txt", "wait 400", "say x"); t.has("and one further up, without opening it", o, 'sel ["up.txt"]'); t.no("nothing is opened", o, "after ")
    o = t.run(*go, "link //somewhere/else/x.txt", "wait 200", "say x", "link file:///C:/Windows/win.ini", "wait 200", "say y"); t.ok("never another computer, nor any other kind", o.count("are followed") >= 2 and 'sel ["n.md"]' in o, o)
    o = t.run(*go, "link https://example.org/x", "panel"); t.has("a page of the web is asked about first", o, "Open this page in the browser?", "https://example.org/x")
@f(126)
def _(t):
    t.put("s.txt"); t.go("pick s.txt", "key ctrl+42", "close"); o = t.run("run starred", "wait 500", "names"); t.ok("a star given right before the end is kept", names(o) == ["s.txt"], o)
@f(127)
def _(t):
    t.first("".join(f"coll=own{n}|all|no|1|Number {n}\nfrom=7fc9b8|{t.d}\n" for n in range(60))); o = t.go("type a.txt", "wait 500", "run keep-search", "wait 200", "say x"); t.has("the 61st collection is refused, not lost later", o, "no room for another collection")
@f(128)
def _(t):
    t.put("n.txt"); t.put("d/x.txt"); W = t.d.upper(); o = t.go(f"told {W}\\N.TXT", "wait 300", "say x", "run zip", "wait 300", "done"); t.ok("a path in capitals is the same file", 'sel ["n.txt"]' in o, o)
LETTER = next(c for c in "QRUVWNOPXYZ" if not os.path.exists(c + ":\\") and not subprocess.run(["subst", c + ":", ROOT], capture_output=True, creationflags=0x08000000).returncode)
began = time.time()
# ---- the menu of the right click: 101 and up ----
def rows(o): return re.findall(r"^panel menu .*", o, re.M)
@f(101)
def _(t):
    for n in ("a.txt", "b.txt", "z.zip", "pic.png", "sub/x.txt"): t.put(n, pack({"in.txt": "x"}) if n == "z.zip" else scene() if n == "pic.png" else "x")
    o = t.go(*[x for n in ("a.txt", "z.zip", "pic.png", "sub") for x in (f"pick {n}", "menu", "panel", "key 1B")], "pick a.txt", "ctrl b.txt", "menu", "panel", "key 1B", "right 500,600", "panel"); r = rows(o)
    if len(r) != 6: return t.ok("a menu for each", False, o)
    has = lambda what, r, yes, no: t.ok(what, all(x in r for x in yes) and not any(x in r for x in no), r)
    has("a file", r[0], ["Cut (Ctrl+X)", "rows: Open (Enter) | Open with", "Copy as path (", "Properties (Alt+Enter) | Show more options"], ["Unpack", "Picture >", "Open in >", "New folder ("])
    has("a zip", r[1], ["Unpack here"], ["Picture >"]); has("a picture", r[2], ["Picture > [Turn to the right"], ["Unpack"])
    has("a folder", r[3], ["Open in > [New window, Terminal", "Pin to the side", "Copy the folder's layout"], ["Open with", "Copy what is in the file"])
    has("several", r[4], ['"2 items"', "Copy as path", "New folder with what is selected"], ["Open (", "Open with", "Copy the picture"])
    has("the empty room", r[5], ["New folder (Ctrl+Shift+N) | New text file", "View > [List and preview *", "Sort by > [Name *", "Refresh (F5)"], ["Cut", "Delete", "Tags", " - | -"])
    t.ok("short", all(x.count(" | ") <= 19 for x in r), [x.count(" | ") for x in r])
@f(102)
def _(t):
    for n in ("a.txt", "b.txt", "c.txt"): t.put(n)
    m = lambda n, *a: [f"pick {n}", "menu", *a, "done"]
    t.go(*m("a.txt", "choose Duplicate")); t.ok("Duplicate", len(t.there()) == 4, t.there())
    t.go(*m("b.txt", "choose Delete")); t.ok("Delete", "b.txt" not in t.there(), t.there())
    t.go(*m("c.txt", "choose Rename", "type d", "key 0D")); t.ok("Rename", "d.txt" in t.there() and "c.txt" not in t.there(), t.there())
    t.go("right 500,600", "choose New folder", "done"); t.ok("New folder", os.path.isdir(t.at("New folder")), os.listdir(t.d))
    o = t.go("pick a.txt", "menu", "choose Star", "wait 200", "menu", "panel"); t.has("Star, and what takes it away", o, "Take the star away")
    o = t.go("pick a.txt", "menu", "choose Properties", "menu", "choose Open with", "menu", "choose Show more options"); t.has("what belongs to Windows is handed over", o, "after Props([", "after With(", "after Menu([")
    o = t.go("right 500,600", "choose Full list", "wait 100", "looks", "right 300,600", "choose Largest", "right 300,600", "choose Size", "right 300,600", "panel"); t.has("a view and an order", o, "looks List", "Size *")
@f(103)
def _(t):
    for n in ("a.txt", "b.txt"): t.put(n)
    o = t.go("pick a.txt", "key 5D", "panel", "key 28", "panel", "key 26", "panel", "key 27", "panel", "key 1B", "panel"); r = rows(o)
    t.ok("arrows", [re.search(r"options at (.*) open", x)[1] for x in r] == ["None", "Some((1, 0))", "Some((0, 0))", "Some((0, 1))"] and "panel none" in o, r)
    o = t.go("pick a.txt", "key shift+79", "type m", "key 27", "panel", "key 28", "panel", "key 25", "panel"); r = rows(o)
    t.ok("into a line with more, and back", [re.search(r"at (.*)", x)[1].strip() for x in r][-1].endswith("open None") and "at Some((2, 0))" in o or "at Some((1" in r[0], r)
    t.go("pick b.txt", "key 5D", "key ctrl+shift+44", "done"); t.ok("a key works while the menu is open", len(t.there()) == 3, t.there())
    o = t.go("pick a.txt", "key 5D", "wait 60", "click 20,600", "panel", "say x"); t.has("a click beside it only closes it", o, "panel none", 'sel ["a.txt"]')
    o = t.go("right 400,167", "wait 60", "panel", "right 400,600", "panel"); r = rows(o); t.ok("a right click beside it opens the next one", len(r) == 2 and r[0] != r[1], r)
@f(104)
def _(t):
    t.put("a.txt"); o = t.run(f"go {t.d}", "wait 350", "pick a.txt", "key 5D", "wait 250", "hot Panel(Entry", "wheel -9", "wait 60", "hot Panel(Entry", size="420x360@1"); v = [(int(a), int(b)) for a, b in re.findall(r"hot Panel\(Entry.*? (\d+),(\d+)\r?$", o, re.M)]
    t.ok("a small window holds all of it", v and all(0 < x < 420 and 0 < y < 360 for x, y in v) and "Show more options" in o, o)
@f(105)
def _(t):
    t.put("s/a.txt"); t.first(f"pin={t.at('s')}\ncoll=mine\tMine\t0\t0\t0\n"); o = t.run("wait 200", "hot Go(")
    at = lambda w: next((f"{m[1]},{m[2]}" for m in re.finditer(rf"hot Go\({w}.*? (\d+),(\d+)\r?$", o, re.M)), None); p = [at(r"Dir\("), at("Bin")]
    if None in p: return t.ok("a pin and the Recycle Bin are there", False, o)
    o = t.run("wait 200", f"right {p[0]}", "wait 60", "panel", f"right {p[1]}", "panel"); r = rows(o)
    t.ok("a pinned folder", len(r) == 2 and all(x in r[0] for x in ("Unpin from the side", "Another name here", "Open in >")) and "Delete" not in r[0] and "Cut" not in r[0], r); t.ok("the Recycle Bin", "Empty the Recycle Bin" in r[-1], r)
    os.makedirs(t.at("s"), exist_ok=True); t.run("wait 200", f"right {p[0]}", "choose Unpin from the side", "wait 100"); t.ok("Unpin", "pin=" not in open(os.path.join(t.store, "tide.txt"), encoding="utf8").read().replace("spin=", ""))
# Bugs that testers found once.
@f(111)
def _(t):
    t.put("a.txt"); t.put("b.txt"); o = t.go("pick a.txt", "key 71", "key ctrl+41", "type b.txt", "key 0D", "wait 60", "say x", "type 2.txt", "key 0D", "done", "say x")
    t.has("a name that is taken is said", o, "Something with that name is already there"); t.ok("and what was typed can be changed", "b.txt2.txt" in t.there() and "a.txt" not in t.there(), (t.there(), o))
    o = t.go("pick b.txt", "key 71", "key ctrl+41", "type b.txt2.txt", "key 09", "wait 60", "say x", "type 3", "key 0D", "key 0D", "done", "say x"); t.ok("Tab does not leave it either", "b.txt2.txt3" in t.there(), (t.there(), o))
    o = t.go("pick b.txt2.txt", "key 71", "key ctrl+41", "type end.txt.", "key 0D", "done", "say x"); t.has("a dot at the end is not dropped in silence", o, "because Windows can't keep a dot at the end"); t.ok("without it", "end.txt" in t.there(), t.there())
@f(112)
def _(t):
    t.put("a.txt"); t.put("c.txt")
    def meanwhile():
        for _ in range(300):
            if os.path.exists(t.at("d.txt")): t.put("a.txt", "somebody else"); return
            time.sleep(0.02)
    w = threading.Thread(target=meanwhile); w.start()
    o = t.go("pick a.txt", "key 71", "key ctrl+41", "type b.txt", "key 0D", "done", "wait 200", "pick c.txt", "key 71", "key ctrl+41", "type d.txt", "key 0D", "done", "wait 900", "key ctrl+alt+5A", "wait 100", "key 28", "key 0D", "wait 60", "panel", "key 0D", "done", "done", "wait 300", "say x", "undo"); w.join()
    t.has("one is one", o, "One newer thing is undone first"); t.ok("the way back stays when it could not be gone", "Renamed a.txt to b.txt" in o[o.rfind("undo ["):] and t.there() == ["a.txt", "b.txt", "c.txt"], (t.there(), o))
@f(113)
def _(t):
    t.put("Köln/Straße.txt"); t.put("Köln/other.txt"); o = t.run("type koln strasse", "wait 500", "names", live=True); t.ok("found without the marks", names(o) == ["Straße.txt"], o)
    o = t.run("type inside:", "wait 900", "names", live=True); t.ok("no word, nothing found", names(o) == [], o)
@f(114)
def _(t):
    o = t.run("go C:\\", "wait 350", "run skip", "wait 60", "panel", "key 1B", "wait 60", "save", "say x"); t.has("a whole drive is asked about", o, "Leave all of C: out of the search?"); t.ok("and stays", "skip=" not in open(os.path.join(t.store, "tide.txt"), encoding="utf8").read(), o)
# What hands know from Windows Explorer.
@f(115)
def _(t):
    t.put("a/one.txt"); t.put("b/two.txt"); t.put("c/x.txt"); t.first(f"coll=mine|all|no|0|Mine\nfrom=7fc9b8|{t.at('a')}\nfrom=e0a458|{t.at('b')}\n")
    o = t.run("place mine", "wait 400", "key ctrl+shift+4E", "panel", "key 28", "key 0D", "done", "say x"); t.has("a folder made up of several asks once where to", o, "Into which folder?"); t.ok("and it goes there", os.path.isdir(t.at("b/New folder")) and not os.path.isdir(t.at("a/New folder")), (t.there(), o))
    o = t.run("place mine", "wait 400", "key ctrl+shift+4E", "key 1B", "done"); t.ok("Esc makes nothing", not os.path.isdir(t.at("a/New folder")), t.there())
    o = t.run("place mine", "wait 400", "press Only(", "wait 200", "key ctrl+shift+4E", "panel", "done"); t.ok("with one of them shown there is nothing to ask", "Into which" not in o and sum(n.startswith("New folder") for d in "ab" for n in os.listdir(t.at(d))) == 2, (t.there(), o))
    o = t.go("view 4", "wait 200", f"go {t.at('c')}", "wait 300", "pick x.txt", "key 09", "place mine", "wait 400", "key 09", "run send", "panel", "key 0D", "done"); t.ok("sending across asks the same", "Into which folder?" in o and "a/x.txt" in t.there() and "c/x.txt" in t.there(), (t.there(), o))
@f(116)
def _(t):
    t.put("a.txt", "x" * 13); t.put("b.txt", "y" * 7); t.put("d/in.txt", "z")
    o = t.go("view 2", "pick a.txt", "reader", "ctrl b.txt", "reader", "ctrl d", "reader"); t.has("how many of how many", o, "1 of 3 selected, 13 B", "2 of 3 selected, 20 B", '"3 of 3 selected"')
    o = t.go("view 2", "wait 100", "reader", "press Order(Largest", "wait 100", "reader", "press Order(Largest", "wait 100", "reader"); t.has("the arrow points where it goes", o, "Name \u2191", "Size \u2193", "Size \u2191"); t.has("in the words of Explorer", o, "Date modified", "Type")
    o = t.go("view 2", "wait 100", "run columns", "type tags", "key 0D", "key 1B", "wait 200", "hot Cmd(\"columns"); at = re.search(r'hot Cmd\("columns"\) "Tags".*? (\d+),(\d+)', o); o2 = t.go("view 2", "wait 200", f"right {at[1]},{at[2]}", "panel") if at else o; t.has("a right click on any heading", o2, "list columns")
@f(117)
def _(t):
    t.put("a.txt")
    for w, s in (("This PC", "MyComputerFolder"), ("network", "NetworkPlacesFolder"), ("Control Panel", "ControlPanelFolder"), ("shell:startup", "startup")): o = t.go(f"type {w}", "wait 300", "key 0D"); t.has(f"{w} belongs to Windows", o, f'after Windows("shell:{s}")')
    o = t.go("type shell:AppsFolder\\x", "wait 300", "key 0D"); t.no("nothing that starts a program", o, "after Windows")
    t.first("", "version=3\nwords=no\nmakers=no\nstay=no\ncolls=own\ntoured=yes\n"); a, b = t.run("say x", "wait 100", "hot Cmd(\"keys"), t.run("say x"); t.ok("other keys are said once", "Some keys mean" in a and "Some keys mean" not in b and "Cmd(" in a, (a, b))
@f(118)
def _(t):
    t.put("a.txt", "\n".join(f"line {n}" for n in range(900))); o = t.go("pick a.txt", "wait 500", "run big", "wait 300", "looked", "key 22", "wait 300", "looked", "say x"); t.ok("Page Down reads on", len(set(re.findall(r"looked .*", o))) == 2 and 'sel ["a.txt"]' in o, o)
    t.put("b.txt"); o = t.go("pick b.txt", "key shift+2E", "done", "say x", "key ctrl+5A", "done"); t.has("Shift and Delete asks the Recycle Bin, too", o, "Recycle Bin"); t.ok("so it comes back", "b.txt" in t.there(), t.there())
@f(119)
def _(t):
    t.put("a.txt", "trip one\nother\ntrip two\n"); o = t.go("pick a.txt", "wait 400", "run big", "wait 200", "run find", "type trip", "wait 100", "reader", "run bar", "type trip 1", "key 08", "key 08", "wait 200", "reader")
    v = re.findall(r'reads (?:\* )?Edit\("([^"]*)"\) "([^"]*)"', o); t.ok("the find bar leaves the keys to the search bar", ("trip", "Find in this file") in v and any(a == "trip" and b.startswith("Search") for a, b in v), v)
@f(120)
def _(t):
    for n in ("left/one.txt", "left/two.txt", "left/three.txt", "right/red.txt", "right/blue.txt"): t.put(n)
    both = (f"go {t.at('left')}", "wait 250", "view 4", "flip", f"go {t.at('right')}", "wait 250", "flip", "wait 100"); o = t.run(*both, "pick two.txt", "reader")
    v = re.findall(r'Row \{ on: (\w+), at: (\d), of: (\d) \} "([a-z]+\.txt)', o); t.ok("both sides are read with their own names", sorted(x[3] for x in v) == ["blue.txt", "one.txt", "red.txt", "three.txt", "two.txt"] and [x[3] for x in v if x[0] == "true"] == ["two.txt"], v); t.has("each list has its name", o, 'List "left"', 'List "right"')
    o = t.run(*both, "late red.txt | ", "say x"); t.has("what is pressed there happens there", o, "\\right |", 'red.txt"]')
@f(121)
def _(t):
    for n in ("a.txt", "b.txt", "c.txt"): t.put(n)
    start = ("pick a.txt", "ctrl b.txt", "ctrl c.txt", "key 71", "wait 100"); o = t.go(*start, *["key 09", "focus"] * 14); v = [m or "" for m in re.findall(r'^focus (?:None|Some\(\("([^(]*)\()', o, re.M)]
    t.ok("Tab reaches every button and comes round again", v.count("BatchPick") >= 7 and "Batch" in v and v.count("") >= 2, o)
    o = t.go(*start, "type new {n}", *["key 09"] * (v.index("Batch") + 2), "focus", "key 0D", "done"); t.ok("and Enter there does it", t.there() == ["new 01.txt", "new 02.txt", "new 03.txt"], (o, t.there()))
    o = t.go("pick new 01.txt", "ctrl new 02.txt", "ctrl new 03.txt", "key 71", "wait 100", "reader", size="520x400@1"); t.has("one name at least is seen in a small window", o, 'Words "new 01.txt"')
@f(122)
def _(t):
    o = t.go("set look own", "sec 0", "wait 100", *["key 09", "focus"] * 60); v = re.findall(r"^focus (.*)$", o, re.M); n = next((i for i, x in enumerate(v) if '"@own' in x), None)
    if n is None: return t.ok("a slider of an own colour can be reached", False, o)
    o = t.go("set look own", "sec 0", "wait 100", *["key 09"] * (n + 1), "get own", "key 27", "get own", "key 27", "get own"); v = re.findall(r"^get.*$|^own.*$", o, re.M) or o.splitlines(); t.ok("arrow keys go on from where it stands", len(set(v)) == 3, v)
@f(123)
def _(t):
    for n in ("left/one.txt", "right/red.txt"): t.put(n)
    o = t.run("set lang de", f"go {t.at('left')}", "wait 250", "view 4", "flip", f"go {t.at('right')}", "wait 250", "flip", "wait 100", "pick one.txt", "wait 100", "hot Across", "reader", size="520x600@1")
    v = [int(x) for x in re.findall(r"^hot Across.* (-?\d+),-?\d+$", o, re.M)]; t.ok("copying across stays in its side", len(v) == 2 and all(0 < x < 260 for x in v), o)
@f(124)
def _(t):
    for n in ("a/one.txt", "b/two.txt"): t.put(n)
    # Pictures of the same thing at the same moment: with small movements, and with none, asked for here or in Windows.
    def pics(env, *first): p = t.at("m.bmp"); o = t.run(*first, "set glow no", f"go {t.at('a')}", "wait 700", "wait 1", f"shot {p}", env=env); return open(p, "rb").read(), o
    pics({}); calm, _ = pics({"TIDE_CALM": "1"}); none, _ = pics({}, "set feel none"); t.ok("without movement everything is where it ends", calm == none)
    o = t.run("set feel heavy", f"go {t.at('a')}", "wait 300", "pick one.txt", "key 2E", "done", "wait 300", "undo", "say x", env={"TIDE_CALM": "1"}); t.has("and works the same", o, "undo [")
@f(129)
def _(t):
    for n in ("a/Box/in.txt", "b/x", "c/x"): t.put(n)
    # Two programs, one after the other, on one clipboard.
    with CLIP:
        t.run(f"go {t.at('a')}", "wait 300", "pick Box", "key ctrl+43", "wait 200"); o = t.run(f"go {t.at('b')}", "wait 300", "key ctrl+56", "done", "say x"); t.ok("what was copied can be pasted when Tide has ended", t.there() == ["a/Box/in.txt", "b/Box/in.txt", "b/x", "c/x"], (o, t.there()))
        t.run(f"go {t.at('b')}", "wait 300", "pick Box", "key ctrl+58", "wait 200"); o = t.run(f"go {t.at('c')}", "wait 300", "key ctrl+56", "done", "say x"); t.ok("and what was cut is moved", t.there() == ["a/Box/in.txt", "b/x", "c/Box/in.txt", "c/x"], (o, t.there()))
    os.makedirs(t.at("fonts")); w = os.path.join(os.environ["SystemRoot"], "Fonts"); o = t.run(f"go {t.at('fonts')}", "wait 200", f"put {w}\\arial.ttf|{t.at('fonts')}", "done", "say x"); t.ok("a font is a file like any other", os.path.exists(t.at("fonts/arial.ttf")), o)
    for n in range(1500): t.put(f"many/{n}.txt")
    o = t.run(f"go {t.at('many')}", "wait 900", "key ctrl+41", "say x", "key ctrl+43", "say x", "clip", clip=True); t.ok("a long list is copied", o.count("many\\\\") == 1500, o[-300:])
def one(n):
    t = T(n)
    try: LIST[n](t)
    except Exception: t.ok("the check itself", False, traceback.format_exc())
    with SAID: print("\n".join(t.said))
    return t.bad, len(t.said)
try:
    # What needs the small drive comes first, a few at a time: each of them reads all of it.
    with ThreadPoolExecutor(8) as p: r = list(p.map(one, [n for n in LIST if not ONLY or n in ONLY]))
finally:
    # Whatever opened one of the files made here is still running, on a desktop nobody sees.
    subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='Notepad.exe'\" | ? { $_.CommandLine -like ('*' + $env:TIDE_MADE + '*') } | % { Stop-Process -Id $_.ProcessId -Force }"], env=dict(os.environ, TIDE_MADE=os.path.basename(ROOT)), creationflags=0x08000000)
    subprocess.run(["subst", LETTER + ":", "/D"], creationflags=0x08000000); shutil.rmtree(ROOT, ignore_errors=True)
bad = sum(x[0] for x in r); print(f"{sum(x[1] for x in r)} checks of {len(r)} features in {time.time() - began:.0f} s, " + (f"{bad} went wrong" if bad else "all good")); OUT.flush(); os._exit(1 if bad else 0)
