"""A made-up PC to take pictures of Tide with: two small drives full of files that belong to nobody.
Usage: python tools/make-world.py <empty folder>      Then: python tools/take-pictures.py <the same folder>"""
import io, os, random, shutil, struct, subprocess, sys, time, wave, zipfile
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.abspath(sys.argv[1]); NOW = time.time(); HOUR, DAY = 3600, 86400
def at(*p): p = os.path.join(ROOT, *p); os.makedirs(os.path.dirname(p), exist_ok=True); return p
def age(p, sec): os.utime(p, (NOW - sec, NOW - sec)); born(p, NOW - sec)
def born(p, t):
    """When it was made counts too: something copied here a minute ago would be new."""
    import ctypes as C
    k = C.windll.kernel32; k.CreateFileW.restype = C.c_void_p
    h = C.c_void_p(k.CreateFileW(p, 0x100, 7, None, 3, 0x02000000, None)); f = C.c_ulonglong(int((t + 11644473600) * 1e7)); k.SetFileTime(h, C.byref(f), None, C.byref(f)); k.CloseHandle(h)
def put(n, data, sec):
    p = at(*n.split("/")); open(p, "wb").write(data.encode() if isinstance(data, str) else data); age(p, sec); return p
def face(size, bold=False): return ImageFont.truetype("segoeuib.ttf" if bold else "segoeui.ttf", size)

# ---- landscapes ----
def ridge(rng, w, rough, tall):
    """One line of hills: noise over noise, each finer and lower."""
    y = np.zeros(w); x = np.arange(w)
    for o in range(7):
        n = 2 + 2 ** o * 2; k = rng.uniform(-1, 1, n + 2); t = x / w * n; i = t.astype(int); f = t - i; f = f * f * (3 - 2 * f)
        y += (k[i] * (1 - f) + k[i + 1] * f) * rough ** o
    return y / np.abs(y).max() * tall
SKIES = {"dawn": ((0x2b3a67, 0xe9896a, 0xffd9a0), 0x3a4468), "day": ((0x3f86c4, 0x9fd0ea, 0xe8f3f2), 0x2f5d5a), "dusk": ((0x1b1f45, 0x7a4a7d, 0xf2a07b), 0x262448), "night": ((0x070b1d, 0x14274a, 0x2f4f74), 0x0b1628), "mist": ((0x8fa5ad, 0xc3cfcc, 0xe9e6da), 0x3d5a5c), "gold": ((0x5b6f8f, 0xf0b36a, 0xfff0c4), 0x4a3b3f), "green": ((0x6fb7c9, 0xcfe6c8, 0xf6f3d2), 0x24513c)}
def rgb(c): return np.array([c >> 16 & 255, c >> 8 & 255, c & 255], float)
def land(seed, sky, w=1800, h=1200, water=False, trees=True, snow=False):
    rng = np.random.default_rng(seed); stops, deep = SKIES[sky]; hor = int(h * rng.uniform(0.52, 0.64))
    t = np.clip(np.arange(h) / hor, 0, 1)[:, None]; a, b, c = map(rgb, stops)
    img = np.where(t < 0.6, a + (b - a) * (t / 0.6), b + (c - b) * ((t - 0.6) / 0.4))[:, None, :].repeat(w, 1)
    yy, xx = np.mgrid[0:h, 0:w]; sx, sy = w * rng.uniform(0.2, 0.8), hor * rng.uniform(0.45, 0.85)
    d = np.hypot(xx - sx, yy - sy); r = h * 0.035
    img += (np.exp(-d / (h * 0.22)) * (70 if sky != "night" else 35))[..., None] * np.array([1, 0.85, 0.6 if sky != "night" else 1])
    img = np.where((d < r)[..., None], np.array([255, 246, 220.]), img)
    if sky == "night":
        n = 500; X, Y = rng.integers(0, w - 2, n), (rng.random(n) ** 1.4 * hor * 0.9).astype(int); img[Y, X] = 235; m = n // 5; img[Y[:m], X[:m] + 1] = 200; img[Y[:m] + 1, X[:m]] = 200
    # Clouds: long and thin.
    noise = Image.fromarray((rng.random((18, 9)) * 255).astype("uint8")).resize((w, hor), Image.BICUBIC); cl = np.clip((np.asarray(noise, float) / 255 - 0.56) * 1.5, 0, 0.3)[..., None]; img[:hor] = img[:hor] * (1 - cl) + (rgb(stops[2]) * 0.6 + 120) * cl
    layers = 5; far = rgb(stops[2]) * 0.55 + rgb(stops[1]) * 0.45
    for i in range(layers):
        k = i / (layers - 1); top = hor - h * 0.13 + k * h * (0.20 if water else 0.42) - ridge(rng, w, 0.52, h * (0.15 - 0.07 * k)); top = np.clip(top, 0, h - 1); col = far * (1 - k) ** 1.2 + rgb(deep) * (1 - (1 - k) ** 1.2)
        inside = yy >= top; shade = np.clip((yy - top) / (h * 0.3), 0, 1)[..., None]; body = col * (1 - 0.12 * shade) + (far - col) * 0.25 * shade
        if snow and i < 2: body = np.where((yy - top < h * 0.045 + ridge(rng, w, 0.7, h * 0.02))[..., None], body * 0.35 + 165, body)
        img = np.where(inside[..., None], body, img)
        if trees and i >= layers - 2:
            im = Image.fromarray(np.clip(img, 0, 255).astype("uint8")); dr = ImageDraw.Draw(im); c2 = tuple(int(v * 0.8) for v in col)
            for x in np.sort(rng.integers(0, w, 170 if i == layers - 1 else 240)):
                s = h * rng.uniform(0.02, 0.05) * (1.7 if i == layers - 1 else 0.8); y = top[min(x, w - 1)] + s * 0.15
                for q in range(3): dr.polygon([(x - s * (0.20 + 0.07 * q), y - s * (0.75 - 0.36 * q)), (x + s * (0.20 + 0.07 * q), y - s * (0.75 - 0.36 * q)), (x, y - s * (1.35 - 0.33 * q))], fill=c2)
            img = np.asarray(im, float)
    if water:
        line = int(h * 0.70); n = h - line; src = np.clip(line - 1 - (np.arange(n) * 1.25).astype(int), 0, line - 1); m = img[src]; wob = (np.sin(np.arange(n) ** 0.72 * 2.1) * np.arange(n) * 0.045).astype(int)
        for y in range(n): m[y] = np.roll(m[y], wob[y], 0)
        dark = np.linspace(0.86, 0.5, n)[:, None, None]; img[line:] = m * dark + rgb(deep) * (1 - dark) * 0.9; img[line:line + 2] += 26
    img += rng.normal(0, 2.4, (h, w, 1)); img *= (1 - 0.22 * (np.hypot((xx - w / 2) / w, (yy - h / 2) / h) ** 2) * 2)[..., None]
    return Image.fromarray(np.clip(img, 0, 255).astype("uint8")).filter(ImageFilter.UnsharpMask(1.2, 40))
def jpg(n, im, sec, taken=True):
    p = at(*n.split("/")); x = im.getexif()
    if taken: d = time.strftime("%Y:%m:%d %H:%M:%S", time.localtime(NOW - sec)); x[0x010F] = "Lumen"; x[0x0110] = "Lumen F2"; x[0x0132] = d; i = x.get_ifd(0x8769); i[0x9003] = d; i[0x829A] = 1 / 250; i[0x829D] = 5.6; i[0x8827] = 100
    im.save(p, quality=88, exif=x); age(p, sec)

# ---- screenshots ----
def paper(w=1440, h=900, c=(17, 20, 26)): im = Image.new("RGB", (w, h), c); return im, ImageDraw.Draw(im)
def png(n, im, sec): p = at(*n.split("/")); im.save(p); age(p, sec)
def chart(title, col, seed):
    im, d = paper(); r = random.Random(seed); d.text((70, 50), title, font=face(44, True), fill=(235, 238, 240)); d.text((70, 112), "Last twelve weeks", font=face(24), fill=(140, 150, 160))
    v = [0.35 + 0.5 * r.random() + 0.02 * i for i in range(12)]
    for i in range(5): d.line([(70, 240 + i * 130), (1370, 240 + i * 130)], fill=(38, 44, 54), width=2)
    for i, x in enumerate(v): d.rounded_rectangle([90 + i * 107, 790 - x * 520, 160 + i * 107, 790], 12, fill=col); d.text((106 + i * 107, 806), f"{i + 1:02}", font=face(22), fill=(140, 150, 160))
    return im
def route(seed, name="Lighthouse walk", far="11.4 km, 3 h 10 min"):
    im, d = paper(c=(226, 232, 226)); r = random.Random(seed)
    for _ in range(26): x, y = r.randint(-200, 1440), r.randint(-200, 900); d.ellipse([x, y, x + r.randint(160, 520), y + r.randint(120, 360)], fill=r.choice([(205, 222, 200), (214, 227, 208), (188, 214, 226)]))
    for _ in range(16): d.line([(r.randint(0, 1440), 0), (r.randint(0, 1440), 900)], fill=(250, 250, 246), width=r.choice([6, 10, 16]))
    p = [(140, 760), (300, 640), (420, 660), (560, 480), (760, 500), (900, 330), (1110, 300), (1260, 140)]; d.line(p, fill=(222, 92, 60), width=12, joint="curve")
    for x, y in (p[0], p[-1]): d.ellipse([x - 20, y - 20, x + 20, y + 20], fill=(222, 92, 60), outline=(255, 255, 255), width=6)
    d.rounded_rectangle([50, 50, 520, 190], 22, fill=(255, 255, 255)); d.text((80, 68), name, font=face(38, True), fill=(32, 40, 44)); d.text((80, 124), far, font=face(28), fill=(96, 108, 112)); return im
def code_shot(seed):
    im, d = paper(c=(20, 22, 28)); r = random.Random(seed); f = ImageFont.truetype("consola.ttf", 28); cols = [(198, 160, 246), (138, 173, 244), (166, 218, 149), (202, 211, 245), (238, 153, 160)]
    L = ["fn main() {", "    let tides = read(\"harbour.csv\");", "    let high = tides.iter().max_by_key(|t| t.height);", "    println!(\"High water at {}\", high.time);", "}", "", "/// Metres above the lowest water of the year.", "fn height(hour: f32, moon: f32) -> f32 {", "    let swing = (hour * PI / 6.2).sin();", "    1.9 + swing * (1.1 + 0.4 * moon.cos())", "}"]
    for i, t in enumerate(L * 2): d.text((40, 40 + i * 42), f"{i + 1:>3}", font=f, fill=(84, 90, 104)); d.text((120, 40 + i * 42), t, font=f, fill=(128, 135, 150) if t.startswith("///") else cols[(i + seed) % 5])
    return im
def note_shot():
    im, d = paper(c=(250, 247, 240)); d.text((90, 80), "Ferry times", font=face(56, True), fill=(40, 44, 50))
    for i, (a, b) in enumerate([("Harbour", "07:40"), ("North pier", "08:15"), ("Island", "08:55"), ("Back again", "17:30"), ("Last boat", "20:10")]): y = 210 + i * 110; d.text((90, y), a, font=face(40), fill=(60, 66, 72)); d.text((1140, y), b, font=face(40, True), fill=(24, 110, 120)); d.line([(90, y + 80), (1330, y + 80)], fill=(222, 216, 204), width=2)
    return im

# ---- other files ----
def tone(sec, hz):
    b = io.BytesIO(); w = wave.open(b, "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); t = np.arange(16000 * sec) / 16000; w.writeframes((np.sin(t * hz * 6.283) * np.exp(-t % 1.5) * 6000).astype("<i2").tobytes()); w.close(); return b.getvalue()
def zipped(v):
    b = io.BytesIO(); z = zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED); [z.writestr(n, d) for n, d in v.items()]; z.close(); return b.getvalue()
def book(name, rows):
    X = "http://schemas.openxmlformats.org/"; cell = lambda c, r, v: f'<c r="{chr(65 + c)}{r}"' + (f"><v>{v}</v></c>" if isinstance(v, (int, float)) else f' t="inlineStr"><is><t>{v}</t></is></c>')
    return zipped({"[Content_Types].xml": f'<Types xmlns="{X}package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>', "_rels/.rels": f'<Relationships xmlns="{X}package/2006/relationships"><Relationship Id="r1" Type="{X}officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook xmlns="{X}spreadsheetml/2006/main" xmlns:r="{X}officeDocument/2006/relationships"><sheets><sheet name="{name}" sheetId="1" r:id="r1"/></sheets></workbook>', "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="{X}package/2006/relationships"><Relationship Id="r1" Type="{X}officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{X}spreadsheetml/2006/main"><sheetData>' + "".join(f'<row r="{r}">' + "".join(cell(c, r, v) for c, v in enumerate(row)) + "</row>" for r, row in enumerate(rows, 1)) + "</sheetData></worksheet>"})
PLAN = """# A week by the sea

Seven days, one small house, **no plans before ten**.

## What we want to do

- [x] Book the ferry
- [x] Ask about bicycles
- [ ] Walk to the lighthouse
- [ ] Look for seals at low water

| Day | Low water | Idea |
|---|---:|---|
| Monday | 09:12 | The long beach |
| Tuesday | 10:03 | Lighthouse walk |
| Wednesday | 10:58 | Museum if it rains |
| Thursday | 11:56 | Boat to the island |

> The sea is never the same twice.

Bring the *good* binoculars this time.
"""
CODE = '''//! When the water is high, and when it is low.
use std::f32::consts::PI;

/// Metres above the lowest water of the year.
pub fn height(hour: f32, moon: f32) -> f32 {
    let swing = (hour * PI / 6.21).sin();
    1.9 + swing * (1.1 + 0.4 * moon.cos())
}

pub fn next_high(from: f32) -> f32 {
    let turn = 12.42; // hours between two high waters
    (from / turn).ceil() * turn + turn / 4.0
}

#[test]
fn never_below_the_ground() {
    for h in 0..500 {
        assert!(height(h as f32 / 10.0, 0.3) > 0.0);
    }
}
'''
def main():
    shutil.rmtree(ROOT, onexc=lambda f, p, e: os.path.exists(p) and (os.chmod(p, 0o700), f(p))); os.makedirs(ROOT)
    S = [("Morning over the bay", "dawn", 1, 20 * HOUR), ("First snow", "mist", 1, 26 * HOUR), ("Lake at noon", "day", 1, 2 * DAY), ("Evening ridge", "dusk", 0, 2.2 * DAY), ("Night camp", "night", 1, 3 * DAY), ("Golden valley", "gold", 0, 3.1 * DAY), ("Harbour lights", "night", 1, 5 * DAY), ("Spring hills", "green", 0, 6 * DAY), ("Low water", "gold", 1, 8 * DAY), ("Fog on the pass", "mist", 0, 9 * DAY), ("Last light", "dusk", 1, 12 * DAY), ("The long beach", "day", 1, 15 * DAY), ("Pine forest", "green", 0, 21 * DAY), ("Red morning", "dawn", 0, 24 * DAY), ("Blue hour", "dusk", 1, 33 * DAY), ("Open sea", "day", 1, 40 * DAY)]
    for i, (n, sky, wet, t) in enumerate(S): size = (1200, 1600) if i in (3, 7, 10) else (1800, 1200) if i % 4 else (2000, 1125); jpg(f"T/Pictures/{n}.jpg", land(40 + i, sky, *size, water=bool(wet), snow=n in ("First snow", "Fog on the pass")), t)
    jpg("X/Phone/Camera/IMG_2041.jpg", land(91, "gold", 1200, 1600, water=True), 5 * HOUR); jpg("X/Phone/Camera/IMG_2038.jpg", land(92, "green", 1600, 1200), 28 * HOUR)
    png("T/Screenshots/Ferry times.png", note_shot(), 40 * 60); png("T/Screenshots/Visitors this quarter.png", chart("Visitors", (94, 184, 196), 5), 3 * HOUR); png("T/Screenshots/Tide program.png", code_shot(1), 27 * HOUR)
    png("X/Phone/Screenshots/Lighthouse walk.png", route(7), 80 * 60); png("X/Phone/Screenshots/Rain and wind.png", chart("Rain and wind", (226, 160, 92), 9), 9 * HOUR); png("X/Phone/Screenshots/Island map.png", route(23, "Around the island", "6.8 km, 1 h 50 min"), 2 * DAY)
    jpg("T/Downloads/garden-plan.jpg", land(77, "green", 1600, 1000), 5 * HOUR, False); jpg("X/Downloads/postcard.jpg", land(78, "dawn", 1500, 1000, water=True), 2 * HOUR, False)
    put("T/Downloads/ferry-season.xlsx", book("Ferry", [["Day", "Boat", "Leaves", "People", "Price"]] + [[d, b, t, p, c] for d, b, t, p, c in [("Mon", "Heron", "07:40", 84, 12.5), ("Mon", "Tern", "12:10", 61, 12.5), ("Tue", "Heron", "07:40", 92, 12.5), ("Wed", "Petrel", "09:00", 48, 9.5), ("Thu", "Heron", "07:40", 77, 12.5), ("Fri", "Tern", "17:30", 118, 14), ("Sat", "Petrel", "08:15", 131, 14), ("Sun", "Heron", "10:00", 125, 14)]]), 90 * 60)
    put("X/Downloads/field-recording.wav", tone(9, 330), 26 * HOUR); put("T/Downloads/recipes.csv", "Dish,Minutes,People\n" + "\n".join(f"{n},{m},{p}" for n, m, p in [("Fish soup", 50, 4), ("Flat bread", 35, 6), ("Apple cake", 70, 8), ("Bean stew", 90, 4)]), 30 * HOUR)
    put("T/Downloads/type-samples.zip", zipped({"Harbour/Harbour Regular.txt": "a" * 900, "Harbour/Harbour Bold.txt": "b" * 700, "read me.txt": "Free to use."}), 31 * HOUR); put("X/Downloads/old-letters.zip", zipped({f"letter {i}.txt": "Dear friend" * 90 for i in range(1, 8)}), 2.4 * DAY)
    put("T/Downloads/Reading list.txt", "The Old Ways\nWaterlog\nThe Outrun\nThe Shipping News\n", 2 * DAY); put("X/Downloads/tide-table.csv", "Day,High,Low\n" + "\n".join(f"{d},{3 + d * 7 % 9}:{d * 13 % 60:02},{9 + d * 5 % 9}:{d * 17 % 60:02}" for d in range(1, 29)), 3 * DAY); put("X/Downloads/player-setup.exe", b"MZ" + bytes(48 << 20), 75 * DAY)
    put("T/Documents/A week by the sea.md", PLAN, 44 * 60); put("T/Documents/Harbour council, notes.txt", "Lamps on the north pier\nNew benches\nFerry times in winter\n" * 6, 18 * HOUR); put("T/Documents/Birds seen.csv", "Bird,Where,How many\nTern,North pier,14\nHeron,River mouth,2\nPetrel,Open sea,5\n", 4 * DAY)
    for d, v in {"Garden": ["Beds.txt", "Seeds 2027.csv"], "House": ["Boiler.txt", "Paint colours.txt"], "Letters": ["To the harbour office.txt"], "Music": ["Songs to learn.txt"]}.items():
        for i, n in enumerate(v): put(f"T/Documents/{d}/{n}", "A few lines about it.\n" * 9, (3 + i * 2 + len(d)) * DAY)
    for n, m, t in [("lighthouse", "A small page that says when the lamp is lit.", 2 * HOUR), ("tide-times", "High and low water for every harbour.", 25 * HOUR), ("shoreline", "Maps of a coast that nobody has seen.", 6 * DAY)]:
        put(f"T/Code/{n}/README.md", f"# {n}\n\n{m}\n", t); put(f"T/Code/{n}/src/main.rs", CODE, t); put(f"T/Code/{n}/Cargo.toml", f'[package]\nname = "{n}"\nversion = "0.1.0"\n', t)
        g = lambda *a: subprocess.run(["git", "-C", os.path.join(ROOT, "T", "Code", n), "-c", "user.name=Nobody", "-c", "user.email=nobody@example.com", *a], capture_output=True, creationflags=0x08000000)
        g("init", "-b", "main"); g("add", "-A"); g("commit", "-m", "First")
        for d, _, f in os.walk(os.path.join(ROOT, "T", "Code", n, ".git")): [(os.chmod(os.path.join(d, x), 0o600), age(os.path.join(d, x), t)) for x in f]
    put("T/Code/lighthouse/src/lamp.rs", "pub fn lit(hour: u32) -> bool { hour < 6 || hour > 19 }\n", 2 * HOUR)
    # A folder is as old as the newest thing in it.
    for d, dirs, files in os.walk(ROOT, topdown=False):
        t = [os.stat(os.path.join(d, x)).st_mtime for x in dirs + files]
        if t: age(d, NOW - max(t))
    # The desktop behind it all.
    land(3, "dusk", 2560, 1440, water=True, trees=False).filter(ImageFilter.GaussianBlur(1.5)).convert("RGBA").save(at("wall.bmp"))
main()
