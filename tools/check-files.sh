#!/bin/bash
# Tries every file action with the real program, without a window, in a scratch folder, and looks at the disk after each.
# Usage: tools/check-files.sh <scratch folder> <any 32-bit .bmp>
set -u
# Only the two drives that are needed: a drive kept by another program may not like how quickly these runs end.
export TIDE_WORLD='C:\=System=90=400;G:\=Second=70=400'
S="${1:?scratch folder}"; BMP="${2:?picture}"; cd "$(dirname "$0")/.."
P="$S/play-$$"; FAR="target/play-$$"; mkdir -p "$P/a/deep/er" "$P/b" "$FAR" "$S/empty-store"
trap 'rm -rf "${P:?}" "${FAR:?}"' EXIT
echo one > "$P/a/one.txt"; echo two > "$P/a/two.txt"; echo d > "$P/a/deep/er/in.txt"; echo u > "$P/a/Имя файла.txt"
W=$(cygpath -w "$P"); G=$(cygpath -w "$PWD/$FAR"); bad=0
T() { TIDE_STORE="$(cygpath -w "$S/empty-store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 900x600@1 "$BMP" "$@" 2>&1; }
is() { local got; got=$(cd "$P" && find . -type f | LC_ALL=C sort | tr '\n' ' '; cd - >/dev/null; cd "$FAR" && find . -type f | LC_ALL=C sort | sed 's/^/FAR/' | tr '\n' ' '); if [ "$got" = "$2" ]; then echo "ok   $1"; else echo "BAD  $1"; echo "     wanted $2"; echo "     found  $got"; bad=1; fi; }
ALL="./a/deep/er/in.txt ./a/one.txt ./a/two.txt ./a/Имя файла.txt "
T "go $W\\a" "wait 300" "pick one.txt" "key 71" "key ctrl+41" "type uno.txt" "key 0D" "done" >/dev/null; is "rename" "./a/deep/er/in.txt ./a/two.txt ./a/uno.txt ./a/Имя файла.txt "
T "go $W\\a" "wait 300" "pick uno.txt" "key 71" "key ctrl+41" "type two.txt" "key 0D" "done" >/dev/null; is "a taken name is refused" "./a/deep/er/in.txt ./a/two.txt ./a/uno.txt ./a/Имя файла.txt "
T "go $W\\a" "wait 300" "pick uno.txt" "key 71" "key ctrl+41" "type one.txt" "key 0D" "done" "pick two.txt" "key 71" "key ctrl+41" "type x.txt" "key 0D" "done" "key ctrl+5A" "done" >/dev/null; is "undo rename" "$ALL"
T "go $W\\a" "wait 300" "key ctrl+41" "key 2E" "done" >/dev/null; is "delete all" ""
rm -rf "${P:?}/a"; mkdir -p "$P/a/deep/er"; echo one > "$P/a/one.txt"; echo two > "$P/a/two.txt"; echo d > "$P/a/deep/er/in.txt"; echo u > "$P/a/Имя файла.txt"
T "go $W\\a" "wait 300" "key ctrl+41" "key 2E" "done" "key ctrl+5A" "done" >/dev/null; is "delete all, undo" "$ALL"
T "go $W\\b" "wait 300" "move $W\\a\\deep;$W\\a\\one.txt|$G" "done" >/dev/null; is "move to another drive" "./a/two.txt ./a/Имя файла.txt FAR./deep/er/in.txt FAR./one.txt "
T "go $W\\b" "wait 300" "move $G\\deep;$G\\one.txt|$W\\a" "done" "move $W\\a\\deep|$G" "done" "key ctrl+5A" "done" >/dev/null; is "and back, undo between drives" "$ALL"
T "go $W\\a" "wait 300" "put $W\\a\\one.txt|$W\\a" "done" "put $W\\a\\deep|$G" "done" "key ctrl+5A" "done" "key ctrl+5A" "done" >/dev/null; is "copy twice, undo twice" "$ALL"
T "go $W\\a" "wait 300" "key ctrl+shift+4E" "done" "key 1B" "wait 200" "key ctrl+5A" "done" >/dev/null; is "new folder, undo" "$ALL"; [ -d "$P/a/New folder" ] && { echo "BAD  folder left behind"; bad=1; }
# The best search result is chosen by the program, so Delete must not touch it until a person has chosen.
T "go $W\\a" "wait 300" "type two" "wait 300" "key 2E" "done" >/dev/null; is "Delete right after a search does nothing" "$ALL"
# --- found by review, 2026-12-27
says() { if grep -qF -- "$2" <<<"$3"; then echo "ok   $1"; else echo "BAD  $1"; echo "     wanted $2"; echo "     said   $3"; bad=1; fi; }
mkdir -p "$P/b/deep"; echo old > "$P/b/deep/old.txt"
O=$(T "go $W\\b" "wait 300" "move $W\\a\\deep|$W\\b" "done" "key ctrl+5A" "done" "say x"); is "undo after joining folders leaves what was there" "./a/one.txt ./a/two.txt ./a/Имя файла.txt ./b/deep/er/in.txt ./b/deep/old.txt "; says "and says why" "can't be undone" "$O"
mv "$P/b/deep/er" "$P/er"; rm -rf "${P:?}/b/deep"; mkdir "$P/a/deep"; mv "$P/er" "$P/a/deep/"; is "(put back by hand)" "$ALL"
O=$(T "go $W\\a" "wait 300" "pick two.txt" "put $W\\a\\one.txt|$W\\a" "done" "say x"); says "a finished copy leaves the selection alone" 'sel ["two.txt"]' "$O"; rm -f "$P/a/one - Copy.txt"
O=$(T "go $W\\a" "wait 300" "pick two.txt" "told $W\\a\\one.txt" "wait 400" "say x"); says "show in folder selects the file asked for" 'sel ["one.txt"]' "$O"
for n in "con" "NUL.txt" "com1"; do O=$(T "go $W\\a" "wait 300" "pick one.txt" "key 71" "key ctrl+41" "type $n" "key 0D" "done" "say x"); says "the name $n is refused" "Windows keeps the name" "$O"; done
T "go $W\\a" "wait 300" "pick one.txt" "key 71" "key ctrl+41" "type foo.txt ." "key 0D" "done" >/dev/null; is "no space or dot at the end of a name" "./a/deep/er/in.txt ./a/foo.txt ./a/two.txt ./a/Имя файла.txt "; mv "$P/a/foo.txt" "$P/a/one.txt"
UP=$(tr a-z A-Z <<<"$W"); O=$(T "go $W\\b" "wait 300" "move $W\\a\\one.txt|$UP\\B" "done" "say x" "key ctrl+5A" "done"); says "capitals in a path make no difference" "one.txt moved to" "$O"; is "and undo works there" "$ALL"
O=$(T "go $W\\a" "wait 300" "pick two.txt" "key 71" "key ctrl+41" "type x.txt" "key 0D" "done" "wait 9300" "type zz" "key ctrl+5A" "done" "say x"); is "undo while writing leaves files alone" "./a/deep/er/in.txt ./a/one.txt ./a/x.txt ./a/Имя файла.txt "; mv "$P/a/x.txt" "$P/a/two.txt"
# --- pinned folders, collections and links to other computers, 2026-12-28
O=$(T "go $W" "wait 300" "pins $W\\a\\deep;$W\\b" "wait 200" "pick a" "key 71" "key ctrl+41" "type A2" "key 0D" "done" "wait 300" "hot Go(Dir" "key ctrl+5A" "done" "wait 300" "say undone" "hot Go(Dir"); says "a pinned folder goes along with a new name above it" "A2\\\\deep" "${O%%undone*}"; says "and back" "a\\\\deep" "${O##*undone}"; is "nothing else moved" "$ALL"
python - "$P/a/away" <<'PY' && { O=$(T "go $W\\a" "wait 300" "told $W\\a\\away" "wait 500" "say x" "hot Pass" "press Pass" "wait 200" "hot Pass"); says "a link to another computer asks first" 'hot Pass "Open it"' "$O"; [ "$(grep -c 'hot Pass' <<<"$O")" = 1 ] && echo "ok   and opens after a yes" || { echo "BAD  asks twice"; bad=1; }; O=$(T "go $W\\a" "wait 300" "pick away" "key 0D" "wait 300" "hot Pass"); says "a double click on one asks too" 'hot Pass' "$O"; }
import ctypes as c, os, struct, sys
d = os.path.abspath(sys.argv[1]); os.mkdir(d); k = c.WinDLL("kernel32", use_last_error=True); k.CreateFileW.restype = c.c_void_p
h = k.CreateFileW(d, 0x40000000, 0, None, 3, 0x02200000, None)
a, b = ("\\??\\UNC\\127.0.0.1\\no-such-share").encode("utf-16-le"), "x".encode("utf-16-le")
body = struct.pack("<4H", 0, len(a), len(a) + 2, len(b)) + a + b"\0\0" + b + b"\0\0"
r = struct.pack("<IHH", 0xA0000003, len(body), 0) + body
ok = k.DeviceIoControl(c.c_void_p(h), 0x900A4, r, len(r), None, 0, c.byref(c.c_ulong()), None); k.CloseHandle(c.c_void_p(h))
if not ok: os.rmdir(d); print("SKIPPED a link to another computer: Windows would not make one,", c.get_last_error())
sys.exit(not ok)
PY
[ -e "$P/a/away" ] || [ -L "$P/a/away" ] && cmd //c rmdir "$(cygpath -w "$P/a/away")"
is "the link was only looked at" "$ALL"
[ $bad = 0 ] && echo "all good"; exit $bad
