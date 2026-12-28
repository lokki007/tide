"""Everything that needs Windows around it: menus, the folder picker, the icon by the clock, and standing in for Explorer.
It moves the mouse, presses keys and changes settings of this user, so it only runs on GitHub's throw-away machines.
Usage: python tools/check-desktop.py <empty scratch folder>"""
import ctypes as C, ctypes.wintypes as W, os, struct, subprocess, sys, time, winreg
if os.environ.get("GITHUB_ACTIONS") != "true": sys.exit("This takes over the mouse and the settings of whoever runs it. It is meant for GitHub's own machines.")
u, g, sh = C.windll.user32, C.windll.gdi32, C.windll.shell32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.PostMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]; u.FindWindowW.restype = u.GetForegroundWindow.restype = W.HWND
here = os.path.abspath(sys.argv[1]); store = os.path.join(here, "store"); files = os.path.join(here, "files"); shots = os.path.join(here, "shots")
for d in (store, shots, os.path.join(files, "sub")): os.makedirs(d, exist_ok=True)
open(os.path.join(files, "one.txt"), "w").write("one")
open(os.path.join(store, "tide.txt"), "w").write("version=4\nwindow=40,40,900,640\nwords=no\nmakers=no\nstay=yes\nhotkey=off\nlook=glass\ncolls=own\ntoured=yes\n")
built = (os.environ.get("TIDE_EXE") or os.path.join(os.path.dirname(os.path.abspath(__file__)), r"..\target\release\tide.exe"))
env = dict(os.environ, TIDE_STORE=store)
P = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
def kind(h): b = C.create_unicode_buffer(60); u.GetClassNameW(h, b, 60); return b.value
def title(h): b = C.create_unicode_buffer(300); u.GetWindowTextW(h, b, 300); return b.value
def shown(k):
    out = []
    def f(h, _):
        if u.IsWindowVisible(h) and kind(h) == k: out.append(h)
        return True
    u.EnumWindows(P(f), 0); return out
def until(f, s=15):
    t = time.time()
    while time.time() - t < s:
        r = f()
        if r: return r
        time.sleep(.05)
def box(h): r = W.RECT(); u.GetWindowRect(h, C.byref(r)); return r
def key(*ks):
    for k in ks: u.keybd_event(k, 0, 0, 0)
    for k in reversed(ks): u.keybd_event(k, 0, 2, 0)
    time.sleep(.4)
def click(x, y, right=False):
    u.SetCursorPos(int(x) - 9, int(y)); time.sleep(.1); u.SetCursorPos(int(x), int(y)); time.sleep(.2)
    for f in ((8, 16) if right else (2, 4)): u.mouse_event(f, 0, 0, 0, 0); time.sleep(.08)
    time.sleep(.5)
def shot(name):
    w, h = u.GetSystemMetrics(0), u.GetSystemMetrics(1); dc = u.GetDC(None); g.CreateCompatibleDC.restype = g.CreateCompatibleBitmap.restype = C.c_void_p
    m = C.c_void_p(g.CreateCompatibleDC(C.c_void_p(dc))); b = C.c_void_p(g.CreateCompatibleBitmap(C.c_void_p(dc), w, h)); g.SelectObject(m, b); g.BitBlt(m, 0, 0, w, h, C.c_void_p(dc), 0, 0, 0x40CC0020)
    i = struct.pack("<IiiHHIIiiII", 40, w, -h, 1, 32, 0, w * h * 4, 0, 0, 0, 0); d = C.create_string_buffer(w * h * 4); g.GetDIBits(m, b, 0, h, d, C.create_string_buffer(i, 40), 0)
    open(os.path.join(shots, name + ".bmp"), "wb").write(struct.pack("<2sIHHI", b"BM", 54 + w * h * 4, 0, 0, 54) + i + d.raw[:w * h * 4])
def tree(path):
    """All of one part of this user's settings, to compare before and after."""
    try: k = winreg.OpenKey(winreg.HKEY_CURRENT_USER, path)
    except FileNotFoundError: return None
    subs, vals, _ = winreg.QueryInfoKey(k)
    r = {"values": sorted(map(repr, (winreg.EnumValue(k, i) for i in range(vals)))), "keys": {n: tree(path + "\\" + n) for n in (winreg.EnumKey(k, i) for i in range(subs))}}
    # An empty one does nothing, and Windows itself makes them.
    r["keys"] = {n: t for n, t in r["keys"].items() if t}
    return r if r["values"] or r["keys"] else None
KEYS = [r"Software\Classes\Directory", r"Software\Classes\Drive", r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}", r"Software\Microsoft\Windows\CurrentVersion\Run"]
bad = 0
def ok(what, good, more=""):
    global bad; bad |= not good; print("ok  " if good else "BAD ", what, "" if good else more, flush=True)
def stop():
    w = u.FindWindowW("TideWindow", None)
    if w: u.PostMessageW(w, 0x10, 7, 0)
    return until(lambda: not u.FindWindowW("TideWindow", None), 10)
def close(k):
    for h in shown(k): u.PostMessageW(h, 0x10, 0, 0)
    until(lambda: not shown(k), 8)

if not u.FindWindowW("Shell_TrayWnd", None): subprocess.Popen(["explorer.exe"]); until(lambda: u.FindWindowW("Shell_TrayWnd", None), 40); time.sleep(5)
print("the taskbar is there:", bool(u.FindWindowW("Shell_TrayWnd", None)), " screen:", u.GetSystemMetrics(0), u.GetSystemMetrics(1), flush=True)
close("CabinetWClass"); before = [tree(k) for k in KEYS]
try:
    subprocess.Popen([built, files], env=env)
    h = until(lambda: shown("TideFolder")); ok("a folder opens in a window", bool(h)); time.sleep(2)
    ok("starting it changes nothing in Windows", [tree(k) for k in KEYS] == before)
    r = box(h[0]); x, y = r.left, r.top; s = u.GetDpiForWindow(h[0]) / 96
    click(x + 305 * s, y + 167 * s); shot("1-chosen")
    click(x + 305 * s, y + 167 * s, right=True); time.sleep(.6); shot("2-own"); key(0x1B); u.keybd_event(0x10, 0, 0, 0); click(x + 305 * s, y + 167 * s, right=True); u.keybd_event(0x10, 0, 2, 0); m = until(lambda: shown("#32768"), 15); time.sleep(.5); shot("2-menu"); ok("Shift and a right click open the menu of Windows", bool(m)); key(0x1B); key(0x1B)
    ok("and Esc closes it", bool(until(lambda: not shown("#32768"), 5)))
    # The picker for the folders of a new collection.
    click(x + 728 * s, y + 31 * s); click(x + 330 * s, y + 317 * s); click(x + 506 * s, y + 233 * s)
    # It belongs to Windows, which can take long over the first one, and has it hidden at first.
    def picker():
        def there(h): c = W.DWORD(); C.windll.dwmapi.DwmGetWindowAttribute(h, 14, C.byref(c), 4); r = box(h); return not c.value and r.right - r.left > 300 and title(h).startswith("Choose one")
        return [h for h in shown("#32770") if there(h)]
    d = until(picker, 60); time.sleep(3); shot("3-picker"); ok("the folder picker opens", bool(d), str([(title(h), box(h).right - box(h).left) for h in shown("#32770")])); key(0x1B)
    ok("and Esc closes it", bool(until(lambda: not picker(), 20)), str([title(h) for h in shown("#32770")])); time.sleep(.6); ok("no empty collection stays", "coll=" not in open(os.path.join(store, "tide.txt"), encoding="utf-8").read()); ok("Tide goes on", bool(u.IsWindow(h[0])) and not u.IsHungAppWindow(h[0]))
    # The icon by the clock.
    class Id(C.Structure): _fields_ = [("size", W.DWORD), ("wnd", W.HWND), ("id", W.UINT), ("guid", C.c_byte * 16)]
    w = u.FindWindowW("TideWindow", None); i = Id(C.sizeof(Id), w, 1); t = W.RECT(); ok("the icon by the clock is there", sh.Shell_NotifyIconGetRect(C.byref(i), C.byref(t)) == 0)
    u.PostMessageW(w, 0x8002, 0, 0x205); m = until(lambda: shown("#32768"), 8); time.sleep(.4); shot("4-clock"); ok("its menu opens", bool(m)); key(0x1B); until(lambda: not shown("#32768"), 5)
    ok("it stops when asked", bool(stop()))
    # Standing in for Explorer.
    subprocess.run([built, "--install", "--folders"], env=env, timeout=30, check=True); ok("it starts by itself after it is switched on", bool(until(lambda: u.FindWindowW("TideWindow", None)))); time.sleep(3)
    subprocess.Popen(["explorer.exe", files]); got = until(lambda: [h for h in shown("TideFolder") if title(h) == "files"], 20); time.sleep(2); shot("5-folder")
    ok("a folder opened through Explorer comes up in Tide", bool(got)); ok("and no Explorer window stays", not shown("CabinetWClass")); close("TideFolder")
    key(0x5B, 0x45); got = until(lambda: shown("TideFolder"), 20); time.sleep(2); shot("6-win-e"); ok("Win+E opens Tide", bool(got)); ok("and no Explorer window stays", not shown("CabinetWClass")); close("TideFolder")
    # And everything given back, with Tide still running and after it has gone.
    subprocess.run([built, "--give-back"], env=env, timeout=30, check=True); now = [tree(k) for k in KEYS]; ok("giving back leaves Windows as it was", now == before, f"\n  before {before}\n  after  {now}")
    key(0x5B, 0x45); got = until(lambda: shown("CabinetWClass"), 25); time.sleep(1.5); shot("7-given-back"); ok("Win+E opens Explorer again", bool(got) and not shown("TideFolder")); close("CabinetWClass")
finally:
    ok("it stops when asked", bool(stop())); c = os.path.join(store, "last-crash.txt"); ok("nothing crashed", not os.path.exists(c), open(c).read() if os.path.exists(c) else "")
sys.exit(bad)
