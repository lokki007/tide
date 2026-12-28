#!/bin/bash
# Tries the eight views and the double window with the real program, without a window, and looks at the disk after each.
# Usage: tools/check-views.sh <scratch folder> <any 32-bit .bmp>
set -u
# Only the two drives that are needed: a drive kept by another program may not like how quickly these runs end.
export TIDE_WORLD='C:\=System=90=400;G:\=Second=70=400'
S="${1:?scratch folder}"; BMP="${2:?picture}"; cd "$(dirname "$0")/.."
P="$S/views-$$"; mkdir -p "$P/a/sub" "$P/b" "$P/store"
trap 'rm -rf "${P:?}"' EXIT
fill() { rm -rf "${P:?}/a" "${P:?}/b"; mkdir -p "$P/a/sub" "$P/b"; for f in one two three; do echo $f > "$P/a/$f.txt"; done; for f in red blue; do echo $f > "$P/b/$f.txt"; done; }
W=$(cygpath -w "$P"); bad=0
T() { TIDE_STORE="$(cygpath -w "$P/store")" timeout 40 "${TIDE_EXE:-./target/release/tide.exe}" --still 1300x700@1 "$BMP" "$@" 2>&1; }
is() { local got; got=$(cd "$P" && find a b -type f | LC_ALL=C sort | tr '\n' ' '); if [ "$got" = "$2" ]; then echo "ok   $1"; else echo "BAD  $1"; echo "     wanted $2"; echo "     found  $got"; bad=1; fi; }
says() { if grep -qF -- "$2" <<<"$3"; then echo "ok   $1"; else echo "BAD  $1"; echo "     wanted $2"; echo "     said   $3"; bad=1; fi; }
not() { if grep -qF -- "$2" <<<"$3"; then echo "BAD  $1"; echo "     found  $2 in $3"; bad=1; else echo "ok   $1"; fi; }
ALL="a/one.txt a/three.txt a/two.txt b/blue.txt b/red.txt "
# a on the left, b on the right, the left side in use. The lists are at x 240-765 and 775-1290.
BOTH=("go $W\\a" "wait 250" "view 4" "flip" "go $W\\b" "wait 250" "flip" "wait 100")
fill; O=$(T "${BOTH[@]}" "say left" "flip" "say right"); says "left shows one folder" "left: $W\\a | 4 rows" "$O"; says "right shows the other" "right: $W\\b | 2 rows" "$O"
O=$(T "go $W\\a" "wait 250" "view 4" "flip" "place home" "wait 250" "flip" "wait 100" "click 400,167" "say x"); says "a click selects with Home on the other side" 'sel ["one.txt"]' "$O"
O=$(T "place home" "wait 250" "view 4" "flip" "go $W\\a" "wait 250" "wait 100" "click 900,167" "say x"); says "and with Home on the left" 'sel ["one.txt"]' "$O"
T "${BOTH[@]}" "pick one.txt" "run send" "done" >/dev/null; is "copy across" "a/one.txt a/three.txt a/two.txt b/blue.txt b/one.txt b/red.txt "
fill; T "${BOTH[@]}" "pick one.txt" "run send-cut" "done" >/dev/null; is "move across" "a/three.txt a/two.txt b/blue.txt b/one.txt b/red.txt "
fill; T "${BOTH[@]}" "pick one.txt" "run send-cut" "done" "key ctrl+5A" "done" >/dev/null; is "move across, undo" "$ALL"
O=$(T "${BOTH[@]}" "pick one.txt" "run send-cut" "done" "wait 300" "say left" "flip" "say right" "key ctrl+5A" "done"); says "the moved file is chosen where it went" 'right: '"$W"'\b | 3 rows, sel ["one.txt"]' "$O"
# Rows are 34 high and begin 116 from the top: red.txt is the second on the right.
fill; O=$(T "${BOTH[@]}" "pick two.txt" "click 900,167" "wait 100" "say now" "key 2E" "done"); says "a click uses the side it is on" 'sel ["red.txt"]' "$O"; is "and Delete takes only what is chosen there" "a/one.txt a/three.txt a/two.txt b/blue.txt "
fill; T "${BOTH[@]}" "pick two.txt" "key 09" "key 2E" "done" >/dev/null; is "Tab to a side with nothing chosen, then Delete: nothing happens" "$ALL"
T "${BOTH[@]}" "pick two.txt" "key 71" "key ctrl+41" "type new.txt" "click 900,167" "done" >/dev/null; is "a rename is finished when the other side is clicked" "a/new.txt a/one.txt a/three.txt b/blue.txt b/red.txt "
fill; O=$(T "${BOTH[@]}" "land 900,500" "land 400,600" "land 400,133" "say after"); X="${W//\\/\\\\}"; says "a drop on the right lands there" "$X\\\\b\")" "$(sed -n 1p <<<"$O")"; says "one on the left stays there" "$X\\\\a\")" "$(sed -n 2p <<<"$O")"; says "one on a folder goes into it" "$X\\\\a\\\\sub\")" "$(sed -n 3p <<<"$O")"; says "and the side in use has not changed" "after: $W\\a" "$O"
O=$(T "${BOTH[@]}" "drag 400,400 1200,120" "say band"); not "a frame drawn over both sides takes only one" 'blue.txt' "$O"; says "namely the one it began on" 'one.txt' "$O"
O=$(T "${BOTH[@]}" "flip" "key ctrl+41" "say all" "flip" "say left"); says "Ctrl+A is for one side" 'all: '"$W"'\b | 2 rows, sel ["blue.txt", "red.txt"]' "$O"; says "the other keeps its own" "left: $W\\a | 4 rows, sel []" "$O"
O=$(T "${BOTH[@]}" "right 900,167" "say x"); says "a right click is about the side it is on" "red.txt" "$O"
O=$(T "go $W\\a" "wait 250" "pick one.txt" "run send-cut" "say x"); says "without a second side it says so" "Show two folders side by side first" "$O"; is "and does nothing" "$ALL"
O=$(T "go $W\\a" "wait 250" "middle 400,133" "pick sub" "key ctrl+0D" "pick one.txt" "key ctrl+0D" "key ctrl+4E"); says "the wheel button opens a folder in its own window" "after New(Dir(\"${W//\\/\\\\}\\\\a\\\\sub\"), None)" "$O"; says "Ctrl+Enter on a file opens its folder with it chosen" "one.txt\"))" "$O"; says "Ctrl+N opens the same folder again" "after New(Dir(\"${W//\\/\\\\}\\\\a\"), None)" "$O"
rm -f "$P/store/tide.txt"; T "go $W\\a" "wait 250" "view 6" "wait 100" >/dev/null; O=$(T "go $W\\a" "wait 250" "looks" "go $W\\b" "wait 250" "looks" "go $W\\a" "wait 250" "looks" "key ctrl+31" "looks"); says "a view is remembered for its folder and no other" "looks Time Time looks Preview Rows looks Time Time looks Preview Rows" "$(tr -d "\r" <<<"$O" | tr "\n" " ")"
O=$(T "go $W\\a" "wait 250" "key ctrl+34" "looks" "key ctrl+38" "looks" "key ctrl+32" "looks" "key ctrl+35" "looks" "key ctrl+33" "looks" "key ctrl+37" "wait 200" "looks"); says "every key gives its view" "looks Two Rows looks Pill Rows looks List Rows looks Wall Wall looks Columns Rows looks Board Board" "$(tr '\n' ' ' <<<"$O" | tr -d '\r')"
fill; T "go $W\\a" "wait 250" "key ctrl+36" "wait 200" "pick one.txt" "key 71" "key ctrl+41" "type 1.txt" "key 0D" "done" >/dev/null; is "rename on the timeline" "a/1.txt a/three.txt a/two.txt b/blue.txt b/red.txt "
[ $bad = 0 ] && echo "all good"; exit $bad
