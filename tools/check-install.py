"""Installs Tide and removes it again, with the real program: on a desktop nobody sees, with folders of its own and a corner of the registry of its own.
Usage: python tools/check-install.py <scratch folder> [tide.exe]"""
import ctypes as C, ctypes.wintypes as W, os, re, shutil, subprocess, sys, time, winreg as R
HERE = os.path.dirname(os.path.abspath(__file__)); k, u = C.windll.kernel32, C.windll.user32
if len(sys.argv) < 2: sys.exit(__doc__)
EXE = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else (os.environ.get("TIDE_EXE") or os.path.join(HERE, r"..\target\release\tide.exe"))
ROOT = os.path.join(os.path.abspath(sys.argv[1]), f"install-{os.getpid()}"); APP = os.path.join(ROOT, "Local"); TMP = os.path.join(ROOT, "Temp"); CORNER = r"Software\TideCheck-install"
for d in (APP, TMP): os.makedirs(d)
u.CreateDesktopW.restype = C.c_void_p
DESK = f"tide-install-{os.getpid()}"; held = u.CreateDesktopW(DESK, None, None, 0, 0x10000000, None); assert held, C.GetLastError()
ENV = {**{n: v for n, v in os.environ.items() if n != "TIDE_STORE"}, "LOCALAPPDATA": APP, "TEMP": TMP, "TMP": TMP, "TIDE_CORNER": CORNER}
bad = []
def ok(what, x):
    print("ok " if x else "BAD", what)
    if not x: bad.append(what)
def run(exe, *a):
    s = subprocess.STARTUPINFO(); s.lpDesktop = DESK
    # Python has no word for the desktop, so the program is started by hand.
    class S(C.Structure): _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desk", W.LPWSTR), ("t", W.LPWSTR)] + [(x, W.DWORD) for x in "abcdefgh"] + [("sh", W.WORD), ("r2", W.WORD), ("r3", C.c_void_p), ("i", C.c_void_p), ("o", C.c_void_p), ("e", C.c_void_p)]
    class I(C.Structure): _fields_ = [("p", C.c_void_p), ("t", C.c_void_p), ("a", W.DWORD), ("b", W.DWORD)]
    s, i = S(), I(); s.cb = C.sizeof(S); s.desk = DESK
    env = C.create_unicode_buffer("\0".join(f"{n}={v}" for n, v in ENV.items()) + "\0\0")
    assert k.CreateProcessW(None, C.create_unicode_buffer(subprocess.list2cmdline([exe, *a])), None, None, False, 0x400, env, None, C.byref(s), C.byref(i)), C.GetLastError()
    k.WaitForSingleObject.argtypes = [C.c_void_p, W.DWORD]; k.GetExitCodeProcess.argtypes = [C.c_void_p, C.c_void_p]; k.TerminateProcess.argtypes = [C.c_void_p, W.UINT]
    if k.WaitForSingleObject(i.p, 40_000): k.TerminateProcess(i.p, 9)
    x = W.DWORD(); k.GetExitCodeProcess(i.p, C.byref(x)); return x.value
def value(key, name):
    try:
        with R.OpenKey(R.HKEY_CURRENT_USER, CORNER + "\\" + key) as h: return R.QueryValueEx(h, name)[0]
    except OSError: return None
def drop(key):
    try:
        with R.OpenKey(R.HKEY_CURRENT_USER, key, 0, R.KEY_ALL_ACCESS) as h:
            while True:
                try: drop(key + "\\" + R.EnumKey(h, 0))
                except OSError: break
        R.DeleteKey(R.HKEY_CURRENT_USER, key)
    except OSError: pass
def hold(p, share=0):
    # Nobody else may read, write or delete it until the answer is called. With 3 only deleting is forbidden.
    k.CreateFileW.restype = C.c_void_p; k.CreateFileW.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]; k.CloseHandle.argtypes = [C.c_void_p]
    h = k.CreateFileW(p, 0x80000000, share, None, 3, 0, None); assert h != C.c_void_p(-1).value
    return lambda: k.CloseHandle(h)
def wait(f):
    t = time.time()
    while time.time() - t < 15:
        if f(): return True
        time.sleep(0.1)
    return False
ENTRY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tide"
at, menu, store = os.path.join(APP, r"Programs\Tide\tide.exe"), os.path.join(APP, r"Menu\Tide.lnk"), os.path.join(APP, "Tide")
def entry(): return value(ENTRY, "UninstallString")
# Somebody else's, in the same folder.
others = ["archive.idx", "draft.old", "forecast.new", "kinds", "marks-not-read-me.md", "mine.txt"]
def write():
    os.makedirs(os.path.join(store, "kinds"), exist_ok=True)
    for n in ("tide.txt", "marks.txt", "marks-not-read (2).txt", "tide.txt.12-3.new", "C.idx", r"kinds\file.txt", r"kinds\file.personal", *others):
        if n != "kinds": open(os.path.join(store, n), "w").write("" if n == r"kinds\file.txt" else "x")
try:
    drop(CORNER)
    ok("it installs", run(EXE, "--install") == 0 and os.path.exists(at) and open(at, "rb").read() == open(EXE, "rb").read())
    ok("it stands among the installed apps", entry() == f'"{at}" --uninstall' and value(ENTRY, "DisplayName") == "Tide" and value(ENTRY, "EstimatedSize") > 1000 and value(ENTRY, "NoModify") == 1)
    ok("and in the Start menu", os.path.exists(menu) and "tide.exe".encode("utf-16-le") in open(menu, "rb").read())
    ok("folders stay with Explorer, and nothing starts by itself", value(r"Software\Classes\Directory\shell", "") is None and value(r"Software\Microsoft\Windows\CurrentVersion\Run", "Tide") is None)
    os.remove(menu)
    ok("a second time changes nothing", run(EXE, "--install") == 0 and entry() and not os.path.exists(menu))
    write(); open(os.path.join(APP, r"Programs\Tide\tide.old1"), "w").write("x")
    ok("it removes itself", run(at, "--uninstall", "--quiet") == 0 and wait(lambda: not os.path.exists(os.path.dirname(at))) and entry() is None)
    ok("the settings were kept", all(os.path.exists(os.path.join(store, n)) for n in ("tide.txt", "marks.txt", "C.idx")))
    ok("nothing is left among the temporary files", wait(lambda: not os.listdir(TMP)))
    ok("it comes back, with its place in the Start menu", run(EXE, "--install") == 0 and os.path.exists(menu))
    # Whoever holds a part of the program: nothing goes, and it says so.
    old = os.path.join(APP, r"Programs\Tide\tide.old1"); open(old, "w").write("x")
    for name, p in (("the program", at), ("its place in the Start menu", menu), ("an older program", old)):
      # A program that nobody else may read can't be started either.
      for share in (3,) if p == at else (3, 0):
        held = hold(p, share); r = run(at, "--uninstall", "--quiet", "--all"); all_there = all(os.path.exists(x) for x in (at, menu, old, os.path.join(store, "tide.txt"))) and entry() is not None; held()
        ok(f"when another program has {name} open{'' if share else ' for itself alone'}, all of it stays, and that is no success", r != 0 and all_there)
    held = hold(os.path.join(store, "marks.txt")); r = run(at, "--uninstall", "--quiet", "--all"); kept = r != 0 and os.path.exists(at) and entry() is not None; held()
    ok("with the settings as well this time", run(at, "--uninstall", "--quiet", "--all") == 0 and wait(lambda: not os.path.exists(os.path.dirname(at))) and not os.path.exists(menu))
    ok("what another program has open keeps the rest here, and that is no success", kept)
    left = os.listdir(store) if os.path.isdir(store) else None
    ok(f"only files that aren't Tide's are still there {left if left != others else ''}", left == others and os.listdir(os.path.join(store, "kinds")) == ["file.personal"])
    ok("nothing is left among the temporary files", wait(lambda: not os.listdir(TMP)))
    left = []
    def look(key):
        with R.OpenKey(R.HKEY_CURRENT_USER, key) as h:
            # Windows itself notes there which parts of it were loaded, for every program, and what it set up for a new person.
            if not re.search(r"\\microsoft\\(advanced inf setup\\ie|windows\\currentversion\\(internet settings|shell extensions(\\cached)?$))", key.lower()): left.extend(f"{key} {R.EnumValue(h, i)[0]}" for i in range(R.QueryInfoKey(h)[1]))
            for i in range(R.QueryInfoKey(h)[0]): look(key + "\\" + R.EnumKey(h, i))
    look(CORNER)
    ok(f"nothing is left in the registry {left or ''}", not left)
finally:
    drop(CORNER); shutil.rmtree(ROOT, ignore_errors=True)
print(f"{len(bad)} BAD" if bad else "all good"); sys.exit(bool(bad))
