#!/bin/bash
# Settings, resizing, collections, many names at once, odd names: tried with the real program, without a window.
# Usage: tools/check-more.sh <scratch folder> <any 32-bit .bmp>
set -u
# Only the two drives that are needed: a drive kept by another program may not like how quickly these runs end.
export TIDE_WORLD='C:\=System=90=400;G:\=Second=70=400'
S="${1:?scratch folder}"; BMP="${2:?picture}"; cd "$(dirname "$0")/.."
P="$S/more-$$"; mkdir -p "$P"
trap 'rm -rf "${P:?}"' EXIT
# Every part has a folder and a store of its own, so that they can run side by side.
part() { D="$P/$1"; mkdir -p "$D/a/sub" "$D/b" "$D/store"; W=$(cygpath -w "$D"); for f in one two three; do echo $f > "$D/a/$f.txt"; done; echo png > "$D/a/pic.png"; echo in > "$D/a/sub/in.txt"; echo red > "$D/b/red.txt"; echo jpg > "$D/b/photo.jpg"; printf 'version=4\nwords=no\nmakers=no\nstay=no\ncolls=own\n' > "$D/store/tide.txt"; }
T() { local x=("${@//land_/land }"); set -- "${x[@]}"; TIDE_STORE="$(cygpath -w "$D/store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 1300x700@1 "$BMP" "$@" 2>&1 | tr -d '\r'; }
ok() { echo "ok   $1"; }; bad() { echo "BAD  $1"; echo "     $2"; }
says() { if grep -qF -- "$2" <<<"$3"; then ok "$1"; else bad "$1" "wanted $2 in: $3"; fi; }
not() { if grep -qF -- "$2" <<<"$3"; then bad "$1" "found $2 in: $3"; else ok "$1"; fi; }
is() { local got; got=$(cd "$D" && find a b -type f | LC_ALL=C sort | tr '\n' ' '); if [ "$got" = "$2" ]; then ok "$1"; else bad "$1" "wanted $2 found $got"; fi; }
grip() { sed -n "s/^grip $1 //p" <<<"$2" | head -1; }

sizes() { part sizes
    O=$(T "go $W\\a" "wait 250" "view 1" "wait 100" "grips"); G=$(grip Side "$O"); X=${G%,*}; Y=${G#*,}
    O=$(T "go $W\\a" "wait 250" "drag $X,$Y $((X + 70)),$Y" "wait 100" "get side" "grips"); says "the side bar follows the hand" "side=286" "$O"; says "and its line moves along" "grip Side $((X + 70))," "$O"
    says "it is remembered" "side=286" "$(T "get side")"
    Q=$(grip Preview "$O"); O=$(T "go $W\\a" "wait 250" "get preview" "drag ${Q%,*},${Q#*,} $((${Q%,*} - 150)),${Q#*,}" "wait 100" "get preview" "grips"); R=$(grip Preview "$O"); D1=$((${Q%,*} - ${R%,*})); [ $D1 -ge 145 ] && [ $D1 -le 155 ] && ok "the preview grows by as much as it is pulled" || bad "the preview" "moved $D1: $O"
    O=$(T "go $W\\a" "wait 250" "drag $((X)),$Y 5,$Y" "wait 100" "get side" "drag 160,$Y 1290,$Y" "wait 100" "get side"); not "the side bar never gets lost" "side=0" "$O"
    O=$(T "set side 9999" "get side" "set zoom 1" "get zoom" "set rows NaN" "get rows"); says "senseless sizes are not taken" "side=460" "$O"; says "nor a zoom nobody can read" "zoom=70" "$O"; not "nor what is no number" "NaN" "$O"
    O=$(T "setup sizes" "wait 200" "press Do(\"widths\")" "get side" "get wtags" "get wplace"); says "all lines go back with one button" "side=216 wtags=120 wplace=180" "$(tr '\n' ' ' <<<"$O")"
    O=$(T "go $W\\a" "wait 250" "view 2" "wait 200" "grips"); Q=$(grip "Wide(Size)" "$O"); O=$(T "go $W\\a" "wait 250" "view 2" "wait 200" "get wsize" "drag ${Q%,*},${Q#*,} $((${Q%,*} - 40)),${Q#*,}" "get wsize"); [ "$(grep -c wsize <<<"$O")" = 2 ] && [ "$(sed -n 1p <<<"$O")" != "$(sed -n 2p <<<"$O")" ] && ok "columns can be made wider" || bad "columns" "$O"
    O=$(T "set zoom 100" "go $W\\a" "wait 250" "view 1" "wait 100" "pick one.txt" "wait 300" "get print" "over 1150,200" "wheel ctrl 1" "get print"); [ "$(sort -u <<<"$O" | grep -c print)" = 2 ] && ok "Ctrl and the wheel make the text in the preview larger" || bad "text size" "$O"
}
settings() { part settings
    for s in look sizes files colls windows privacy keys about; do O=$(T "setup $s" "wait 60" "shot $(cygpath -w "$D/x.bmp")"); [ -z "$O" ] && [ -s "$D/x.bmp" ] && ok "settings: $s opens" || bad "settings: $s" "$O"; rm -f "$D/x.bmp"; done
    O=$(T "setup files" "wait 200" "get hidden" "press Set(\"hidden\"" "get hidden" "wheel -30" "wait 250" "press Set(\"single\"" "get single"); says "a switch switches" "hidden=yes" "$O"; says "and another" "single=yes" "$O"
    O=$(T "get hidden" "get single"); says "both are remembered" "hidden=yes" "$O"; says "really both" "single=yes" "$O"
    O=$(T "go $W\\a" "wait 250" "click 500,133" "wait 100" "say x"); says "one click opens now" "a\\sub" "$O"; T "set single no" >/dev/null
    O=$(T "setup look" "wait 100" "press Set(\"look\", \"paper\"" "get look" "over 1100,400" "wheel -20" "wait 600" "press Do(\"reset-look\")" "get look"); says "a theme can be chosen" "look=paper" "$O"; says "and everything put back" "look=tint" "$O"
    O=$(T "key ctrl+BC" "wait 100" "press Setup" "say x"); not "Ctrl and comma opens the settings" "nothing to press" "$O"
    O=$(T "set look nonsense" "get look" "set feel 5" "get feel" "set accent zz" "get accent"); not "words that mean nothing are not taken" "nonsense" "$O"
}
colls() { part colls
    printf 'coll=mine|all|no|0|Mine\nfrom=7fc9b8|%s\\a\n' "$W" >> "$D/store/tide.txt"
    O=$(T "place mine" "wait 300" "say x"); says "a collection of one folder" "5 rows" "$O"
    O=$(T "add mine $W\\b;$W\\a" "wait 200" "place mine" "wait 300" "say x" "colls"); says "a second folder joins, the first is not taken twice" "7 rows" "$O"
    O=$(T "place mine" "wait 300" "say x"); says "it is remembered" "7 rows" "$O"
    [ "$(grep -c ^from= "$D/store/tide.txt")" = 2 ] && [ "$(grep ^from= "$D/store/tide.txt" | cut -d'|' -f1 | sort -u | wc -l)" = 2 ] && ok "each folder has its own colour" || bad "colours" "$(cat "$D/store/tide.txt")"
    O=$(T "place mine" "wait 300" "press Only(Some(" "wait 100" "say x"); says "a click on a colour shows only that folder" "2 rows" "$O"
    O=$(T "setup colls" "open mine" "wait 200" "press Coll(Only(\"mine\", Pictures" "wait 200" "place mine" "wait 300" "say x"); says "only the pictures" "2 rows" "$O"
    O=$(T "setup colls" "open mine" "wait 200" "press Coll(Only(\"mine\", All" "press Coll(Deep(\"mine\"" "wait 300" "place mine" "wait 400" "say x" "colls"); says "looking inside the folders is remembered" "deep=true" "$O"
    O=$(T "setup colls" "open mine" "wait 200" "press Coll(Drop(\"mine\", 1" "wait 200" "place mine" "wait 300" "colls"); not "a folder can be taken out" '\\b"' "$O"
    is "and nothing on the disk was touched" "a/one.txt a/pic.png a/sub/in.txt a/three.txt a/two.txt b/photo.jpg b/red.txt "
    O=$(T "setup colls" "open mine" "wait 200" "press Coll(Remove(\"mine\"" "wait 200" "colls"); not "a collection can be removed" "coll mine" "$O"; is "the files stay where they are" "a/one.txt a/pic.png a/sub/in.txt a/three.txt a/two.txt b/photo.jpg b/red.txt "
    O=$(T "setup colls" "wait 200" "press Coll(New" "wait 200" "colls"); says "a new one can be made" "coll " "$O"; O=$(T "setup colls" "wait 200" "press Coll(New" "wait 200" "cancel" "wait 100" "colls" "say x"); says "the picker can be closed" "x: " "$O"; not "and nothing stays when no folder is picked" "coll $(sed -n 's/.*Folders("\([a-z0-9]*\)", true).*/\1/p' <<<"$O")" "$O"
}
names() { part names
    N=("go $W\\a" "wait 250" "pick one.txt" "key shift+28" "key shift+28" "say sel" "key 71" "wait 150")
    O=$(T "${N[@]}" "type trip {n}" "wait 50" "key 0D" "done" "say x"); says "three are chosen" "three.txt" "$O"; B=$(ls "$D/a" | grep -c '^trip 0'); [ "$B" = 3 ] && ok "three get new names in one go" || bad "many names" "$(ls "$D/a") $O"
    T "go $W\\a" "wait 250" "key ctrl+41" "key 71" "type x" "key 1b" "done" >/dev/null; [ "$(ls "$D/a" | grep -c '^trip 0')" = 3 ] && ok "Esc changes nothing" || bad "Esc" "$(ls "$D/a")"
    rm -rf "${D:?}/a" "${D:?}/b" "${D:?}/store"; part names
    T "${N[@]}" "type trip {n}" "wait 50" "key 0D" "done" "key ctrl+5A" "done" >/dev/null; is "and undo takes all of it back" "a/one.txt a/pic.png a/sub/in.txt a/three.txt a/two.txt b/photo.jpg b/red.txt "
    echo mine > "$D/a/trip 02.txt"; T "${N[@]}" "type trip {n}" "wait 50" "key 0D" "done" >/dev/null; [ "$(cat "$D/a/trip 02.txt")" = mine ] && ok "a file that has the name already is never written over" || bad "written over" "$(ls "$D/a")"
}
odd() { part odd
    # Names that mean something to a command line must mean nothing here.
    for n in 'a & echo x' '100%TEMP%' 'semi;colon' "quote's" '(paren) ^caret' '-dash' '%1' 'Имя' '日本 語'; do mkdir -p "$D/a/$n"; echo i > "$D/a/$n/in.txt"; O=$(T "go $W\\a\\$n" "wait 250" "say x"); says "opens: $n" "$n | 1 rows" "$O"; done
    O=$(T "told select:$W\\a\\semi;colon\\in.txt" "wait 300" "say x"); says "show in folder with an odd name" 'sel ["in.txt"]' "$O"
    O=$(T "go $W\\not there at all" "wait 300" "say x"); not "a path that is not there leads nowhere" "Dir" "$O"
    mkdir -p "$D/pic"; O=$(T "go $W\\pic" "wait 200" "picture $W\\pic" "done"); [ "$(ls "$D/pic" | grep -c png)" = 1 ] && head -c 8 "$D/pic/"*.png | grep -q PNG && ok "a copied picture becomes a file" || bad "picture" "$O $(ls "$D/pic")"
    O=$(T "wait 1200" "type sys" "wait 50" "part G:\\\\" "wait 300" "say x"); not "a drive that is taken away takes nothing down" "panicked" "$O"; says "and the rest goes on" "rows" "$O"
    # Broken files in the store.
    head -c 300000 /dev/urandom > "$D/store/G.idx"; head -c 5000 /dev/urandom > "$D/store/words.txt"; head -c 5000 /dev/urandom > "$D/store/tide.txt"
    O=$(T "go $W\\a" "wait 300" "type one" "wait 200" "key 1b" "say x"); says "broken files of its own do not stop it" "rows" "$O"; not "or make it fall over" "panicked" "$O"
}
fixed() { part fixed
    O=$(T "go $W\\a" "wait 250" "view 8" "wait 150" "unseen" "pick one.txt" "key 71" "key 1b" "say x"); says "the bar view" "unseen" "$O"
    mkdir -p "$D/many"; for i in $(seq 100 160); do echo > "$D/many/f$i.txt"; done
    O=$(T "go $W\\many" "wait 300" "view 1" "pick f100.txt" "key 22" "say pg"); not "Page Down goes one page, not to the end" 'f160.txt' "$O"; not "and does move" 'sel ["f100.txt"]' "$O"
}
# Everything two reviews found before the first release, so that none of it comes back.
again() { part again
    # A collection of two folders.
    printf 'coll=mine|all|no|0|Mine\nfrom=7fc9b8|%s\\a\nfrom=e3aa5c|%s\\b\n' "$W" "$W" >> "$D/store/tide.txt"
    O=$(T "place mine" "wait 300" "land 600,650" $(for y in $(seq 160 34 400); do echo "land_600,$y"; done)); says "dropped between the files of two folders: nowhere" "lands None" "$O"; says "dropped on a folder in it: there" 'sub' "$O"
    O=$(T "place mine" "wait 300" "press Only(Some(" "wait 100" "land 600,650"); not "with one folder picked out it goes there" "lands None" "$O"
    O=$(T "place mine" "wait 300" "press Only(Some(" "wait 100" "say x" "setup colls" "open mine" "wait 200" "press Coll(Drop(\"mine\", 0" "press Coll(Drop(\"mine\", 0" "add mine $W\\a" "wait 200" "place mine" "wait 300" "say x"); says "a folder that left the collection is not looked for any more" "5 rows" "$(tail -1 <<<"$O")"
    printf 'coll=two|all|no|0|Two\nfrom=7fc9b8|%s\\a\nfrom=e3aa5c|%s\\b\n' "$W" "$W" >> "$D/store/tide.txt"
    O=$(T "go $W\\a" "wait 250" "pick one.txt" "key 71" "type uno" "key 0D" "done" "remove two" "colls" "setup colls" "wait 100" "key ctrl+5A" "wait 100" "colls"); [ "$(grep -c '^coll two' <<<"$O")" = 1 ] && ok "a removed collection comes back with undo" || bad "collection undo" "$O"
    [ -f "$D/a/uno.txt" ] && ok "and that undo leaves the files alone" || bad "undo reached a file" "$(ls "$D/a")"
    O=$(T "go $W\\a" "wait 250" "pick uno.txt" "key 71" "type one" "key 0D" "done" "setup look" "wait 100" "key ctrl+5A" "done" "say x"); [ -f "$D/a/one.txt" ] && ok "undo in the settings never touches a file" || bad "undo in the settings" "$(ls "$D/a") $O"
    O=$(T "go $W\\a" "wait 250" "pick one.txt" "ctrl two.txt" "ctrl two.txt" "say x"); says "taken out of the selection, it is not the one acted on" 'cur Some("one.txt")' "$(grep ^cur <<<"$O" | tail -1)"
    O=$(T "go $W\\a" "wait 250" "view 1" "wait 100" "pick two.txt" "wait 200" "press Take(" "say x"); says "a click in the preview keeps the selection" 'sel ["two.txt"]' "$O"
    O=$(T "set zoom 70" "key ctrl+BD" "get zoom" "set zoom 100"); says "smaller at the smallest stays there" "zoom=70" "$O"
    O=$(T "set stay no" "get hotkey" "set hotkey ctrl" "get stay"); says "no key without staying ready" "hotkey=off" "$O"; says "and a key means staying ready" "stay=yes" "$O"
    O=$(T "go $W\\a" "wait 200" "go \\\\no-such-pc-here\\share" "wait 200" "say x"); says "a pasted path to another computer only waits for Enter" "another computer" "$O"; says "and nothing is opened" "a | 5 rows" "$O"
    T "go $W\\a" "wait 200" "view 4" "wait 200" "view 1" "set remember no" "place home" >/dev/null; grep -q "^recent=\|^second=\|^kept=.*\\\\" "$D/store/tide.txt" && bad "remember off" "$(cat "$D/store/tide.txt")" || ok "folders are not remembered once that is off"
    # A list that changes between two clicks.
    mkdir -p "$D/c/bbb" "$D/c/ccc"; mkdir "$D/c/aaa"; attrib +h "$(cygpath -w "$D/c/aaa")"
    O=$(T "set hidden no" "go $W\\c" "wait 300" "click 500,133" "say x" "double 500,133" "wait 200" "say y"); says "two clicks open a folder" "c\\bbb" "$O"
    O=$(T "set hidden no" "go $W\\c" "wait 300" "click 500,133" "key ctrl+48" "wait 200" "double 500,133" "wait 200" "say y"); says "but not one that slid under the pointer" "$(basename "$D")\\c | 3 rows" "$O"; T "set hidden no" >/dev/null
    # The way back in columns: their number stays while one is made wider.
    mkdir -p "$D/d1/d2/d3"; T4() { TIDE_STORE="$(cygpath -w "$D/store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 2600x700@1 "$BMP" "$@" 2>&1 | tr -d '\r'; }
    O=$(T4 "go $W\\d1\\d2\\d3" "wait 200" "view 3" "wait 300" "grips"); Q=$(grip "Column(0)" "$O"); A=$(grep -c "grip Column" <<<"$O")
    O=$(T4 "go $W\\d1\\d2\\d3" "wait 200" "view 3" "wait 300" "hold ${Q%,*},${Q#*,} $((${Q%,*} + 500)),${Q#*,}" "wait 100" "grips"); [ "$A" -gt 1 ] && [ "$(grep -c "grip Column" <<<"$O")" = "$A" ] && ok "no column goes away under the hand" || bad "columns" "$A then $O"; T "set col 216" "view 1" >/dev/null
    T3() { TIDE_STORE="$(cygpath -w "$D/store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 1280x700@1 "$BMP" "$@" 2>&1 | tr -d '\r'; }
    O=$(T3 "go $W\\d1\\d2\\d3" "wait 200" "view 3" "wait 300" "grips"); Q=$(grip "Column(0)" "$O"); [ "$(grep -c "grip Column" <<<"$O")" = 2 ] && ok "columns on a small laptop" || bad "columns on a small laptop" "$O"
    O=$(T3 "go $W\\d1\\d2\\d3" "wait 200" "view 3" "wait 300" "drag ${Q%,*},${Q#*,} $((${Q%,*} + 300)),${Q#*,}" "wait 200" "grips"); [ "$(grep -c "grip Column" <<<"$O")" = 2 ] && ok "a column made wider stays there" || bad "a wider column" "$O"; T "set col 216" "view 1" >/dev/null
    O=$(TIDE_STORE="$(cygpath -w "$D/store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 520x500@1 "$BMP" "go $W\\d1\\d2\\d3" "wait 200" "view 3" "wait 300" "grips" 2>&1); grep -q "grip Column" <<<"$O" && ok "a column even in a small window" || bad "columns at 520" "$O"; T "view 1" >/dev/null
    # Shortcuts that lead nowhere, are broken, or lead to a server: shown like any file, by every view.
    mkdir "$D/links"; : > "$D/links/empty.lnk"; head -c 300 /dev/urandom > "$D/links/junk.lnk"
    powershell -NoProfile -c "\$s=New-Object -ComObject WScript.Shell; foreach(\$x in @(@('gone','C:\nothing here\x.exe'),@('works',\"\$env:SystemRoot\explorer.exe\"),@('folder',\"\$env:SystemRoot\"),@('server','\\\\no-such-pc-here\a\x.exe'))){\$l=\$s.CreateShortcut('$W\links\'+\$x[0]+'.lnk'); \$l.TargetPath=\$x[1]; \$l.Save()}"
    O=$(T "go $W\\links" "wait 700" "pick gone.lnk" "wait 400" "pick empty.lnk" "wait 400" "view 5" "wait 400" "view 1" "wait 200" "say x"); says "broken shortcuts do no harm" "links | 6 rows" "$O"
    # One empty and one broken file of every kind that is drawn or read in its own way.
    mkdir "$D/junk"; for e in lnk url website ico cur ani png jpg gif bmp webp svg heic mp4 mkv mp3 pdf txt md json docx xlsx zip exe dll msi scf theme library-ms ttf html psd ""; do : > "$D/junk/empty.$e"; head -c 5000 /dev/urandom > "$D/junk/junk.$e"; done 2>/dev/null; N=$(ls "$D/junk" | wc -l)
    O=$(for v in 1 5 6 2; do echo "view $v"; echo "wait 900"; done | { mapfile -t A; T "go $W\\junk" "wait 900" "${A[@]}" "say x"; }); says "empty and broken files of every kind do no harm" "junk | $N rows" "$O"
    mapfile -t A < <(ls "$D/junk" | while read -r f; do echo "pick $f"; echo "wait 90"; done); O=$(T "go $W\\junk" "wait 500" "${A[@]}" "say x"); says "nor does looking at each of them" "junk | $N rows" "$O"
    O=$(T "go $W\\a\\..\\b" "wait 300" "say x"); says "steps back in a path" "$(basename "$D")\\b | " "$O"; O=$(T "go ${W//\\//}/a" "wait 300" "say x"); says "slashes the other way round" "$W\\a | " "$O"
    # Taking out one folder can be undone, too.
    O=$(T "setup colls" "open mine" "wait 200" "add mine $W\\b" "press Coll(Drop(\"mine\", 0" "wait 100" "colls" "press Undo" "wait 100" "colls"); A=$(grep '^coll mine' <<<"$O" | head -1); Z=$(grep '^coll mine' <<<"$O" | tail -1); [ "$(grep -o 'again' <<<"$A" | wc -l)" = 1 ] && [ "$(grep -o 'again' <<<"$Z" | wc -l)" = 2 ] && ok "a folder taken out of a collection comes back with undo" || bad "folder undo" "$O"
    # Words read from pictures.
    echo '5	x	zebra' > "$D/store/picture-words.txt"; T "say x" >/dev/null; [ ! -e "$D/store/picture-words.txt" ] && ok "text from before does not outlive the switch" || bad "old text kept" ""
    T "set words yes" >/dev/null
    printf '5\t%s\\a\\pic.png\thello zebra crossing\n5\t%s\\a\\gone.png\tzebra\n' "$W" "$W" > "$D/store/picture-words.txt"
    O=$(T "type zebra" "wait 250" "say x"); says "words in pictures are found when that is on" "pic.png" "$O"
    O=$(T "set words no" "type zebra" "wait 250" "say x"); not "and not when it is off" "pic.png" "$O"; [ ! -e "$D/store/picture-words.txt" ] && ok "switching it off forgets what was read" || bad "words kept" "$(cat "$D/store/picture-words.txt")"
}
# What hands know from Windows Explorer. Nothing here may touch a file that nobody meant.
hands() { part hands
    rm "$D"/a/*.*; for f in Alpha Beta Bravo Zebra; do echo $f > "$D/a/$f.txt"; done; ALL="a/Alpha.txt a/Beta.txt a/Bravo.txt a/Zebra.txt a/sub/in.txt "; rm "$D"/b/*; IN=("go $W\\a" "wait 250")
    O=$(T "${IN[@]}" "pick Alpha.txt" "key ctrl+4C" "hand" "key ctrl+41" "say x" "key 2E" "hand" "key ctrl+5A" "hand" "key 1B" "hand" "done"); says "Ctrl+L writes the way here and chooses it" "bar \"$(sed 's/\\/&&/g' <<<"$W\\a")\" (0, " "$O"; says "Ctrl+A there is about the text" 'sel ["Alpha.txt"]' "$O"; says "and Delete empties the text" 'bar "" (0, 0) in it true' "$O"; says "which comes back with Ctrl+Z" "a\" ($(( ${#W} + 2 )), " "$O"; says "Esc leaves it all" 'cur None chosen 0 bar "" (0, 0) in it false' "$O$(T "${IN[@]}" "key ctrl+4C" "key 1B" "hand")"; is "and no file was touched" "$ALL"
    O=$(T "${IN[@]}" "key ctrl+4C" "type ..\\b" "key 0D" "wait 300" "say x"); says "steps back can be written" "hands\\b | " "$O"
    O=$(T "${IN[@]}" "pick Beta.txt" "key ctrl+46" "key ctrl+58" "key 2E" "key 08" "say x"); is "an empty search field keeps Delete to itself" "$ALL"
    T "${IN[@]}" "pick Beta.txt" "key ctrl+52" "key 75" "key shift+75" "key ctrl+54" "key ctrl+45" "key 72" "done" >/dev/null; is "Ctrl+R, F6, Ctrl+T, Ctrl+E and F3 change nothing on the disk" "$ALL"
    O=$(T "${IN[@]}" "view 1" "wait 100" "key 75" "focus" "key 75" "focus" "key 75" "focus" "key 75" "focus" "hand" "key 75" "hand" "key 28" "hand"); says "F6 walks to the bar" "Back" "$O"; says "and comes round to the files" 'cur Some("sub") chosen 0' "$O"; says "where the arrows go on" 'cur Some("Alpha.txt") chosen 1' "$O"
    O=$(T "${IN[@]}" "pick Alpha.txt" "key ctrl+28" "key ctrl+28" "hand" "key ctrl+20" "say x" "key ctrl+20" "say y"); says "Ctrl and the arrows only move the outline" 'cur Some("Bravo.txt") chosen 1' "$O"; says "Ctrl+Space adds what it is on" 'x: '"$W"'\a | 5 rows, sel ["Alpha.txt", "Bravo.txt"]' "$O"; says "and takes it out again" 'y: '"$W"'\a | 5 rows, sel ["Alpha.txt"]' "$O"
    O=$(T "${IN[@]}" "run groups" "key 28" "key 28" "key 0D" "wait 200" "press Fold(\"Documents\")" "wait 100" "key 23" "say x" "key ctrl+41" "say y"); says "End stays out of what is folded up" 'x: '"$W"'\a | 5 rows, sel ["sub"]' "$O"; says "and so does Ctrl+A" 'y: '"$W"'\a | 5 rows, sel ["sub"]' "$O"
    O=$(T "${IN[@]}" "go $W\\b" "wait 200" "key 08" "wait 200" "say x"); says "Backspace goes back to where one was" "hands\\a | " "$O"
    O=$(T "set leap yes" "${IN[@]}" "type b" "say x" "type b" "say y" "wait 1000" "type ze" "say z"); says "a letter jumps to a name when that is chosen" 'x: '"$W"'\a | 5 rows, sel ["Beta.txt"]' "$O"; says "the same letter goes on to the next" 'sel ["Bravo.txt"]' "$O"; says "more letters are one word" 'sel ["Zebra.txt"]' "$O"
    O=$(T "set leap no" "${IN[@]}" "pick Alpha.txt" "wait 700" "click 330,201" "wait 900" "hand" "click 700,150" "hand"); says "a slow second click on a name changes it" 'renaming None' "$O"
    O=$(T "${IN[@]}" "view 2" "key alt+50" "looks" "key alt+50" "looks" "key ctrl+shift+31" "looks" "hand" "key ctrl+shift+36" "looks"); says "Alt+P brings the preview and takes it away" "looks Preview Rows looks List Rows" "$(tr '\n' ' ' <<<"$O")"; says "Ctrl+Shift+1 gives large pictures" "Grid" "$O"; says "of the largest size" "thumb 260" "$O"
    T "${IN[@]}" "pick Beta.txt" "key 71" "key ctrl+41" "type Beta.md" "key 0D" "done" >/dev/null; is "another ending is asked about first" "$ALL"
    T "${IN[@]}" "pick Beta.txt" "key 71" "key ctrl+41" "type Beta.md" "key 0D" "key 0D" "done" >/dev/null; is "and done when that is confirmed" "a/Alpha.txt a/Beta.md a/Bravo.txt a/Zebra.txt a/sub/in.txt "; mv "$D/a/Beta.md" "$D/a/Beta.txt"
    T "${IN[@]}" "pick Beta.txt" "key 71" "key ctrl+41" "type Alpha.txt" "click 700,600" "done" >/dev/null; is "a click beside a name that is taken replaces nothing" "$ALL"
    O=$(T "${IN[@]}" "hot Go(Bin"); XY() { sed -n "s/^hot $1.* \([0-9]*,[0-9]*\)\$/\1/p" <<<"$O" | tail -1; }; B=$(XY "Go(Bin"); O=$(T "${IN[@]}" "view 1" "wait 100" "pick Alpha.txt" "land $B" "land 1080,31" "land 1200,300" "land 500,600"); says "the Recycle Bin takes what is dropped on it" 'lands Some("tide:bin")' "$(sed -n 1p <<<"$O")"; [ "$(sed -n 2,3p <<<"$O" | grep -c None)" = 2 ] && ok "beside the files nothing can be dropped" || bad "drops beside" "$O"; says "among them it can" "hands" "$(sed -n 4p <<<"$O")"
}
# The same with a drive that is known by name: a small one, made for this.
known() { part known
    for L in Q R U V W N O; do [ -e "/${L,,}/" ] || { subst "$L:" "$W" 2>/dev/null && break; }; done
    K() { TIDE_STORE="$(cygpath -w "$D/store")" TIDE_LIVE=1 TIDE_WORLD="$L:\\=Small=1=2" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 1300x700@1 "$BMP" "$@" 2>&1 | tr -d '\r'; }
    printf 'coll=mine|all|yes|0|Mine\nfrom=7fc9b8|%s:\\a\nfrom=e3aa5c|%s:\\b\n' $L $L >> "$D/store/tide.txt"
    echo 'echo ran > "%~dp0ran.txt"' > "$D/a/start-me.bat"
    O=$(K "ready" "place mine" "wait 400" "say x"); says "a collection with everything inside its folders" "8 rows" "$O"
    O=$(K "ready" "place mine" "wait 400" "pick in.txt" "key 71" "type inside" "key 0D" "done" "say x"); says "a new name shows at once, deep inside as well" 'sel ["inside.txt"]' "$O"
    (sleep 1.2; echo > "$D/a/sub/later.txt") & O=$(K "ready" "place mine" "wait 4200" "say x"); wait $!; says "a file another program makes deep inside shows up" "9 rows" "$O"
    O=$(K "ready" "type sub" "key 0D" "say x" "wait 300" "key 0D" "wait 300" "say y"); says "Enter before the answer opens nothing" "x: Home" "$O"; says "and after it the right thing" "a\\sub" "$O"
    O=$(K "ready" "type start-me" "wait 300" "key 0D" "wait 200" "say x"); says "a program found by name needs a second Enter" "Press Enter again to start start-me.bat" "$O"; [ ! -e "$D/a/ran.txt" ] && ok "and has not run" || bad "it ran" ""
    O=$(K "ready" "type start-me" "wait 300" "key 0D" "wait 100" "key 1B" "wait 100" "type start-me" "wait 300" "key 0D" "wait 300" "say x"); [ ! -e "$D/a/ran.txt" ] && ok "a new search has to be asked again" || bad "it ran" "$O"
    O=$(K "ready" "type red" "wait 300" "pick red.txt" "key 71" "type green" "key 0D" "done" "say x"); says "a result that gets another name stays in the results" '"green.txt"' "$O"
    O=$(K "ready" "type .txt" "wait 300" "pick one.txt" "ctrl green.txt" "key 71" "wait 100" "type both" "key 0D" "done" "say x"); ls "$D/a" "$D/b" | grep -q '^both' && ok "results from two folders get new names together" || bad "names from results" "$O $(ls "$D/a" "$D/b")"
    O=$(K "ready" "place mine" "wait 300" "type photo" "wait 300" "press Narrow(true" "wait 300" "say x"); says "a search can stay inside a collection" "photo.jpg" "$O"
    O=$(K "ready" "place mine" "wait 300" "type mine-not" "wait 300" "press Narrow(true" "wait 300" "say x"); says "and finds nothing from outside it" " 0 rows" "$O"
    O=$(K "ready" "type inside" "wait 300" "say w" "press Narrow(false, Pictures" "wait 200" "key 1b" "wait 100" "type inside" "wait 300" "say x"); says "a new search begins with everything" "inside.txt" "$O $(find "$D/a" "$D/b")"
    # What another program writes shows up in the preview.
    echo "first version" > "$D/a/note.txt"; (sleep 4; echo "second version, longer" > "$D/a/note.txt") & O=$(K "ready" "go $L:\\a" "wait 300" "pick note.txt" "wait 500" "preview" "wait 5500" "preview"); wait $!; says "the preview shows a text" "first version" "$O"; says "and follows when it changes" "second version" "$O"; rm "$D/a/note.txt"
    subst "$L:" //D
}
for p in sizes settings colls names odd fixed again hands known; do $p > "$P/$p.out" 2>&1 & done; wait
cat "$P"/*.out; if grep -q "^BAD" "$P"/*.out; then exit 1; fi; echo "all good, $(cat "$P"/*.out | grep -c '^ok') checks"
