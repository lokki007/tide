"""What somebody hears who can't see the screen: asks the real window through Windows itself, the way Narrator does.
The window opens on a desktop nobody sees, so it disturbs nobody. Needs comtypes.
Usage: python tools/check-reader.py <empty scratch folder> [names to print everything]"""
import ctypes as C, ctypes.wintypes as W, os, shutil, subprocess, sys, time
HERE = os.path.abspath(sys.argv[1]); INSIDE = "--inside" in sys.argv; ALL = "names" in sys.argv
OUT = os.path.join(HERE, "reader.txt")
u, k = C.windll.user32, C.windll.kernel32

if not INSIDE:
    shutil.rmtree(os.path.join(HERE, "reader"), ignore_errors=True); os.makedirs(HERE, exist_ok=True)
    u.CreateDesktopW.restype = C.c_void_p
    desk = f"tide-reader-{os.getpid()}"
    assert u.CreateDesktopW(desk, None, None, 0, 0x10000000, None), C.GetLastError()
    class SI(C.Structure): _fields_ = [("cb", W.DWORD), ("a", W.LPWSTR), ("desk", W.LPWSTR), ("title", W.LPWSTR), ("n", W.DWORD * 8), ("w", W.WORD * 2), ("r", C.c_void_p), ("h", C.c_void_p * 3)]
    class PI(C.Structure): _fields_ = [("p", W.HANDLE), ("t", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]
    si, pi = SI(), PI(); si.cb = C.sizeof(si); si.desk = "winsta0\\" + desk
    line = subprocess.list2cmdline([sys.executable, "-X", "utf8", os.path.abspath(__file__), *sys.argv[1:], "--inside"])
    if os.path.exists(OUT): os.remove(OUT)
    assert k.CreateProcessW(None, C.create_unicode_buffer(line), None, None, False, 0x08000000, None, None, C.byref(si), C.byref(pi)), C.GetLastError()
    late = k.WaitForSingleObject(pi.p, 110000); code = W.DWORD(1)
    if late: k.TerminateProcess(pi.p, 1)
    k.GetExitCodeProcess(pi.p, C.byref(code))
    print(open(OUT, encoding="utf8").read() if os.path.exists(OUT) else "nothing was said"); sys.exit(1 if late else code.value)

sys.stdout = sys.stderr = open(OUT, "w", encoding="utf8", buffering=1)
sys.coinit_flags = 0  # whoever waits for events must not stand in their way
import comtypes, comtypes.client
comtypes.client.GetModule("UIAutomationCore.dll")
from comtypes.gen import UIAutomationClient as A
at = os.path.join(HERE, "reader"); store = os.path.join(at, "store"); files = os.path.join(at, "files")
os.makedirs(store); os.makedirs(os.path.join(files, "Letters"))
for n in range(60): open(os.path.join(files, f"paper {n:02}.txt"), "w").write(f"This is paper {n}\n")
open(os.path.join(files, "Letters", "to anna.txt"), "w").write("Dear Anna")
open(os.path.join(store, "tide.txt"), "w", newline="\n").write("version=3\nwindow=40,40,1300,860\nwords=no\nmakers=no\nstay=no\nhotkey=off\nlook=glass\ncolls=own\ntoured=yes\nlang=en\n")
exe = os.path.join(os.path.dirname(os.path.abspath(__file__)), r"..\target\release\tide.exe")
tide = subprocess.Popen([exe, files], env=dict(os.environ, TIDE_STORE=store, TIDE_WORLD="C:\\=System=90=400"))
bad = 0
def ok(what, good, more=""):
    global bad
    bad += not good; print(("ok   " if good else "WRONG ") + what + ("" if good else f"\n      {more}"))
P = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
def shown():
    out = []
    def f(h, _):
        b = C.create_unicode_buffer(60); u.GetClassNameW(h, b, 60)
        if b.value == "TideFolder" and u.IsWindowVisible(h): out.append(h)
        return True
    u.EnumWindows(P(f), 0); return out
def until(f, s=6):
    t = time.time()
    while True:
        try: r = f()
        except (comtypes.COMError, AttributeError): r = None
        if r or time.time() - t > s: return r
        time.sleep(.05)
def finish():
    for h in shown(): u.PostMessageW(h, 16, 0, 0)
    try: tide.wait(4)
    except subprocess.TimeoutExpired: tide.kill()
    print("everything is read out" if not bad else f"{bad} WRONG"); sys.stdout.flush(); os._exit(1 if bad else 0)

def broke(*x):
    global bad
    import traceback; traceback.print_exception(*x); bad += 1; finish()
sys.excepthook = broke
win = until(shown, 15)
if not win: ok("a window opens", False, tide.poll()); finish()
auto = comtypes.client.CreateObject(A.CUIAutomation8, interface=A.IUIAutomation5)
root = auto.ElementFromHandle(win[0]); every = auto.CreateTrueCondition()
def things(scope=A.TreeScope_Descendants):
    v = root.FindAll(scope, every); return [v.GetElement(i) for i in range(v.Length)]
def find(name, kind=None, exact=True): return next((e for e in things() if ((e.CurrentName == name) if exact else name in e.CurrentName) and kind in (None, e.CurrentControlType)), None)
def way(e, p, i): x = e.GetCurrentPattern(p) if e else None; return x.QueryInterface(i) if x else None
def press(e): way(e, A.UIA_InvokePatternId, A.IUIAutomationInvokePattern).Invoke()
def switch(e): return way(e, A.UIA_TogglePatternId, A.IUIAutomationTogglePattern)
KIND = {getattr(A, n): n[4:-13] for n in dir(A) if n.startswith("UIA_") and n.endswith("ControlTypeId")}
B, S, L, T, E, X, D = (getattr(A, f"UIA_{n}ControlTypeId") for n in ("Button", "Slider", "ListItem", "Text", "Edit", "CheckBox", "Document"))
def tell(v):
    for e in v: print("      ", KIND.get(e.CurrentControlType), repr(e.CurrentName[:90]), e.CurrentAcceleratorKey)

heard = []
class Hears(comtypes.COMObject):
    _com_interfaces_ = [A.IUIAutomationFocusChangedEventHandler, A.IUIAutomationNotificationEventHandler, A.IUIAutomationPropertyChangedEventHandler]
    def HandleFocusChangedEvent(self, s):
        try: heard.append(("focus", s.CurrentName))
        except comtypes.COMError as e: heard.append(("focus", str(e)))
    def HandleNotificationEvent(self, s, k, p, t, a): heard.append(("news", t))
    def HandlePropertyChangedEvent(self, s, p, v): heard.append(("value", str(v.value if hasattr(v, "value") else v)))
ears = Hears()
auto.AddFocusChangedEventHandler(None, ears.QueryInterface(A.IUIAutomationFocusChangedEventHandler))
auto.AddNotificationEventHandler(root, A.TreeScope_Subtree, None, ears.QueryInterface(A.IUIAutomationNotificationEventHandler))

# Nobody clicks into a window on a hidden desktop, and one without the keyboard has nothing to tell about it.
him, me = u.GetWindowThreadProcessId(win[0], None), k.GetCurrentThreadId()
def front():
    u.AttachThreadInput(me, him, True); u.SetFocus(None); time.sleep(.1); u.SetFocus(win[0]); got = u.GetFocus(); u.AttachThreadInput(me, him, False); return got == win[0]
print("     the window has the keyboard:", until(front))
ok("the window has the name of the folder", until(lambda: root.CurrentName == "files"), root.CurrentName)
rows = until(lambda: [e for e in things() if e.CurrentControlType == L]) or []
ok("the files are in a list", len(rows) > 10 and rows[0].CurrentName.startswith("Letters, Folder"), [r.CurrentName for r in rows[:3]])
if rows:
    p = [rows[1].GetCurrentPropertyValue(A.UIA_PositionInSetPropertyId), rows[1].GetCurrentPropertyValue(A.UIA_SizeOfSetPropertyId)]
    ok("a file knows its place among all of them", p == [2, 61], p)
    w = W.RECT(); u.GetWindowRect(win[0], C.byref(w)); r = rows[1].CurrentBoundingRectangle
    ok("a file is where it is drawn", w.left < r.left < r.right < w.right and w.top < r.top < r.bottom < w.bottom, (r.left, r.top, r.right, r.bottom))
    ok("the list has a name", auto.ControlViewWalker.GetParentElement(rows[1]).CurrentName == "files")
def whole(where):
    v = things(); none = [e for e in v if not e.CurrentName.strip()]
    ids = [tuple(e.GetRuntimeId()) for e in v]
    ok(f"{where}: all {len(v)} things have a name and are told apart", len(v) > 8 and not none and len(set(ids)) == len(ids), [KIND.get(e.CurrentControlType) for e in none] or "the same twice")
    if ALL: tell(v)
    return v
whole("a folder")

r = find("paper 03", L, False)
until(front); way(r, A.UIA_SelectionItemPatternId, A.IUIAutomationSelectionItemPattern).Select()
ok("a file can be chosen", until(lambda: find("paper 03", L, False).CurrentHasKeyboardFocus))
ok("moving to a file is told", until(lambda: any(h[0] == "focus" and h[1].startswith("paper 03") for h in heard)), heard)
page = until(lambda: next((e for e in things() if e.CurrentControlType == D), None))
ok("the preview can be read", until(lambda: "This is paper 3" in way(find("Preview", D), A.UIA_ValuePatternId, A.IUIAutomationValuePattern).CurrentValue))
u.PostMessageW(win[0], 0x100, 0x28, 0); u.PostMessageW(win[0], 0x101, 0x28, 0)
ok("the arrow keys tell the next file", until(lambda: any(h[0] == "focus" and h[1].startswith("paper 04") for h in heard)), heard)

press(find("Letters", L, False))
ok("a folder can be opened", until(lambda: root.CurrentName == "Letters" and find("to anna.txt", L, False)), root.CurrentName)
press(until(lambda: find("Back", B, False)))
ok("and left again", until(lambda: root.CurrentName == "files"), root.CurrentName)

e = until(lambda: find("Search, or go to a path"))
press(e) if e.CurrentControlType == B else None
e = until(lambda: find("Search, or go to a path", E))
ok("the search is a field to write in", e)
if e:
    del heard[:]
    way(e, A.UIA_ValuePatternId, A.IUIAutomationValuePattern).SetValue("paper 07")
    ok("what was written stands in it", until(lambda: way(find("Search, or go to a path", E), A.UIA_ValuePatternId, A.IUIAutomationValuePattern).CurrentValue == "paper 07"))
    ok("what a search found is told", until(lambda: any(h[0] == "news" for h in heard)), heard)
    u.PostMessageW(win[0], 0x100, 0x1B, 0)

s = until(lambda: find("Settings", B)); press(s)
until(lambda: find("Close the settings", B))
# The way through the settings is a row of buttons. The one that is open has none.
for name in ("Sizes", "First screen", "Files", "Search", "Collections", "Rules", "Windows", "Privacy", "Shortcuts", "About", "Look"):
    b = until(lambda: find(name, B), 2)
    if not b: ok(f"the settings for {name}", False, "no way there"); continue
    press(b); until(lambda: not find(name, B), 2); time.sleep(.25)
    v = whole(f"settings, {name}")
    if name == "Sizes":
        q = [way(e, A.UIA_RangeValuePatternId, A.IUIAutomationRangeValuePattern) for e in v if e.CurrentControlType == S]
        ok("sliders say where they stand", q and all(x.CurrentMinimum <= x.CurrentValue <= x.CurrentMaximum for x in q), len(q))
        if q:
            n = next(e.CurrentName for e in v if e.CurrentControlType == S); g = lambda: way(find(n, S), A.UIA_RangeValuePatternId, A.IUIAutomationRangeValuePattern)
            n = n.split(",")[0]; g = lambda: way(find(n, S, False), A.UIA_RangeValuePatternId, A.IUIAutomationRangeValuePattern)
            to = round((g().CurrentMinimum + g().CurrentMaximum) / 2); g().SetValue(to)
            ok(f"a slider can be moved ({n})", until(lambda: abs(g().CurrentValue - to) < 1.5), [e.CurrentName for e in things() if e.CurrentControlType == S])
    if name == "Files":
        n = next((e.CurrentName for e in v if e.CurrentControlType == X), None); was = switch(find(n, X)).CurrentToggleState; switch(find(n, X)).Toggle()
        ok(f"a switch can be switched ({n})", until(lambda: switch(find(n, X)).CurrentToggleState != was)); switch(find(n, X)).Toggle()
press(find("Close the settings", B))
ok("the settings close", until(lambda: not find("Close the settings", B)))

# ---- what only a real window can show ----
u.SendMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]; u.SendMessageW.restype = C.c_ssize_t
def key(h, vk, *mods):
    """A key with others held down, as if that window had the keyboard."""
    him, me = u.GetWindowThreadProcessId(h, None), k.GetCurrentThreadId(); held = (C.c_ubyte * 256)(); none = (C.c_ubyte * 256)()
    for m in mods: held[m] = 0x80
    u.AttachThreadInput(me, him, True); u.SetKeyboardState(held); u.SendMessageW(h, 0x100, vk, 0); u.SetKeyboardState(none); u.AttachThreadInput(me, him, False)
CTRL, SHIFT = 0x11, 0x10
top = lambda: bool(u.GetWindowLongW(win[0], -20) & 8)
r = find("Maximize", B).CurrentBoundingRectangle
ok("resting on the button for a large window offers the layouts of Windows", u.SendMessageW(win[0], 0x84, 0, ((r.top + r.bottom) // 2) << 16 | (r.left + r.right) // 2) == 9)
r = find("Minimize", B).CurrentBoundingRectangle
ok("the button beside it does not", u.SendMessageW(win[0], 0x84, 0, ((r.top + r.bottom) // 2) << 16 | (r.left + r.right) // 2) != 9)
key(win[0], ord("O"), CTRL, SHIFT); ok("a window stays on top", until(top)); key(win[0], ord("O"), CTRL, SHIFT); ok("and is among the others again", until(lambda: not top()))
t = time.time(); [things() for _ in range(5)]; print(f"     {(time.time() - t) * 200:.0f} ms to ask for everything on screen")
ok("Tide is still there", tide.poll() is None, tide.poll())

# ---- all windows come back after a restart ----
def start(*a):
    global tide
    tide = subprocess.Popen([exe, *a], env=dict(os.environ, TIDE_STORE=store, TIDE_WORLD="C:\\=System=90=400"))
def stop():
    b = u.FindWindowW("TideWindow", None); u.PostMessageW(b, 16, 7, 0)
    try: tide.wait(10)
    except subprocess.TimeoutExpired: ok("Tide stops when asked", False); tide.kill()
def title(h): b = C.create_unicode_buffer(300); u.GetWindowTextW(h, b, 300); return b.value
def where(h): r = W.RECT(); u.GetWindowRect(h, C.byref(r)); return r.left, r.top, r.right, r.bottom
stop(); f = os.path.join(store, "tide.txt"); s = [l for l in open(f, encoding="utf8").read().splitlines() if not l.startswith(("start=", "remember="))]
open(f, "w", encoding="utf8", newline="\n").write("\n".join(s + ["start=all", "remember=yes"]) + "\n")
start(files); one = until(shown, 15); subprocess.run([exe, os.path.join(files, "Letters")], env=dict(os.environ, TIDE_STORE=store)); two = until(lambda: len(shown()) == 2 and shown())
ok("a second folder gets a window of its own", two and sorted(map(title, two)) == ["Letters", "files"], [title(h) for h in shown()])
for n, h in enumerate(sorted(two or [], key=title)): u.SetWindowPos(h, None, 60 + 90 * n, 70 + 40 * n, 900 + 60 * n, 620, 0x14)
time.sleep(.6); before = sorted((title(h), where(h)) for h in shown()); stop(); start()
ok("both are back where they were", until(lambda: sorted((title(h), where(h)) for h in shown()) == before, 10), (before, sorted((title(h), where(h)) for h in shown())))
stop(); shutil.rmtree(os.path.join(files, "Letters")); start(); until(shown, 10); time.sleep(1)
ok("one whose folder is gone is passed over", [title(h) for h in shown()] == ["files"], [title(h) for h in shown()])
stop(); start(os.path.join(files, "..")); ok("asked for a folder, that one is there, too", until(lambda: "reader" in [title(h) for h in shown()], 10), [title(h) for h in shown()])
finish()
