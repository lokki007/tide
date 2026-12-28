"""Clicks in a real window, with the messages Windows sends for a mouse, and looks at what was written down.
What a click does is checked without a window elsewhere; this is about the clicks arriving at all.
Usage: python tools/check-window.py <empty scratch folder> [x,y on the screen for the window]"""
import ctypes as C, ctypes.wintypes as W, os, subprocess, sys, time
u = C.windll.user32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.PostMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]
here = os.path.abspath(sys.argv[1]); at = sys.argv[2] if len(sys.argv) > 2 else "40,40"
os.makedirs(here, exist_ok=True)
kept = os.path.join(here, "tide.txt")
open(kept, "w").write(f"version=4\nwindow={at},900,640\nwords=no\nmakers=no\nstay=yes\nhotkey=off\nlook=glass\ntoured=yes\n")
exe = (os.environ.get("TIDE_EXE") or os.path.join(os.path.dirname(os.path.abspath(__file__)), r"..\target\release\tide.exe"))
env = dict(os.environ, TIDE_STORE=here, TIDE_WORLD="C:\\=System=1=2")
P = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
def owned(p, kind):
    out = []
    def f(h, _):
        b = C.create_unicode_buffer(40); u.GetClassNameW(h, b, 40); o = W.DWORD(); u.GetWindowThreadProcessId(h, C.byref(o))
        if b.value == kind and o.value == p.pid: out.append(h)
        return True
    u.EnumWindows(P(f), 0); return out
def until(f, s=15):
    t = time.time()
    while time.time() - t < s:
        r = f()
        if r: return r
        time.sleep(.05)
bad = 0
def ok(what, good):
    global bad; bad |= not good; print("ok  " if good else "BAD ", what)
if u.FindWindowW("TideWindow", None): sys.exit("Tide is running already; this needs it closed")
p = subprocess.Popen([exe, here], env=env)
try:
    h = until(lambda: [h for h in owned(p, "TideFolder") if u.IsWindowVisible(h)]); ok("a window opens", bool(h))
    if h:
        h = h[0]; time.sleep(1.5); k = u.GetDpiForWindow(h) / 96
        r = W.RECT(); u.GetClientRect(h, C.byref(r)); ok(f"it has the size it was given, {r.right / k:.0f} wide", abs(r.right / k - 900) < 3)
        def send(m, x, y, w=0): u.PostMessageW(h, m, w, int(y * k) << 16 | int(x * k)); time.sleep(.05)
        def click(x, y): send(0x200, x, y); send(0x201, x, y, 1); send(0x202, x, y); time.sleep(.6)
        look = lambda: next((l[5:] for l in open(kept, encoding="utf-8").read().splitlines() if l.startswith("look=")), "")
        click(728, 31)
        click(539, 293); ok("the settings open and a look can be chosen by clicking", bool(until(lambda: look() == "tint", 3)))
        click(749, 401); ok("and another one", bool(until(lambda: look() == "sheet", 3)))
finally:
    for w in owned(p, "TideWindow"): u.PostMessageW(w, 0x10, 7, 0)
    try: p.wait(10); ok("it stops when asked", True)
    except subprocess.TimeoutExpired: p.kill(); ok("it stops when asked", False)
sys.exit(bad)
