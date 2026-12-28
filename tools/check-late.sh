#!/bin/bash
# What comes late, or twice, or while something else is up, never lands on the wrong thing.
# Usage: [TIDE_OTHER=<folder on another drive>] tools/check-late.sh <scratch folder> <any 32-bit .bmp>
export LC_ALL=C.UTF-8 MSYS2_ARG_CONV_EXCL='*'
cd "$(dirname "$0")/.." || exit 1
S="$(cygpath -ua "$1")"; BMP="$(cygpath -wa "$2")"; [ -d "$S" ] || { echo "no such folder: $1"; exit 1; }
P="$S/late-$$"; mkdir -p "$P"; bad=0
# T <own folder> <commands>: every part has settings and files of its own, so they can run side by side.
T() { local d="$1"; shift; TIDE_STORE="$(cygpath -w "$P/$d/store")" timeout 50 "${TIDE_EXE:-./target/release/tide.exe}" --still 1100x700@1 "$BMP" "$@" 2>&1; }
new() { mkdir -p "$P/$1/store" "$P/$1/a" "$P/$1/b" "$P/$1/c"; printf 'version=4\ntoured=yes\ncolls=own\n' > "$P/$1/store/tide.txt"; W="$(cygpath -w "$P/$1")"; }
there() { (cd "$P/$1" && find a b c -type f | LC_ALL=C sort | tr '\n' ' '); }
ok() { echo "ok   $1"; }; no() { echo "BAD  $1: $2"; touch "$P/bad"; }
is() { [ "$2" = "$3" ] && ok "$1" || no "$1" "$3"; }
says() { grep -qF -- "$2" <<<"$3" && ok "$1" || no "$1" "$3"; }
never() { grep -qF -- "$2" <<<"$3" && no "$1" "$3" || ok "$1"; }
# till <condition>: for half a minute at most.
till() { for _ in $(seq 300); do eval "$1" && return; sleep 0.05; done; }

late() {
    new late; echo x > "$P/late/a/p.jpg"; echo x > "$P/late/a/q.pdf"
    printf 'coll=downloads|all|no|0|Downloads\nfrom=7fc9b8|%s\\a\n' "$W" >> "$P/late/store/tide.txt"
    O=$(T late "go $W\\a" "wait 300" "run sort-downloads" "key ctrl+shift+50" "wait 700" "panel")
    says "a question that comes late does not take the place of another" "panel list box" "$O"
    O=$(T late "go $W\\a" "wait 300" "run sort-downloads" "wait 250" "key 0D" "panel" "wait 600" "key 0D" "done" "panel")
    says "a key on its way to the window answers no question" "panel plan" "$O"; is "and a moment later it does" "" "$(cd "$P/late/a" && ls -p | grep -v /)"
}
back() {
    new back; for n in one two three; do echo $n > "$P/back/a/$n.txt"; done
    local R=("go $W\\a" "wait 300" "pick one.txt" "key 71" "key ctrl+41" "type uno.txt" "key 0D" "done" "wait 200" "pick two.txt" "key 71" "key ctrl+41" "type dos.txt" "key 0D" "done" "wait 200" "run done" "wait 100" "key 28" "key 0D" "panel")
    O=$(T back "${R[@]}" "put $W\\a\\three.txt|$W\\b" "done" "key 0D" "done" "say x")
    says "undoing several only takes back what was named" "Something else was done meanwhile" "$O"; is "and leaves everything" "a/dos.txt a/three.txt a/uno.txt b/three.txt " "$(there back)"
    mv "$P/back/a/dos.txt" "$P/back/a/two.txt"; mv "$P/back/a/uno.txt" "$P/back/a/one.txt"
    O=$(T back "${R[@]}" "key 0D" "done" "wait 300" "undo"); is "with nothing in between all of it goes back" "a/one.txt a/three.txt a/two.txt b/three.txt " "$(there back)"; says "and can be done again" 'undo [] redo 2' "$O"
}
colls() {
    new colls; printf 'coll=mine|all|no|0|Mine\nfrom=7fc9b8|%s\\a\nfrom=e0a458|%s\\b\n' "$W" "$W" >> "$P/colls/store/tide.txt"
    O=$(T colls "setup colls" "open mine" "wait 200" "press Coll(Drop(\"mine\", 0" "wait 100" "add mine $W\\c" "wait 100" "key ctrl+5A" "wait 100" "colls" "wait 50" "run redo" "wait 100" "colls")
    A=$(grep '^coll mine' <<<"$O" | head -1); Z=$(grep '^coll mine' <<<"$O" | tail -1)
    is "undo gives a collection its folder back and keeps the new one" 3 "$(grep -oE '\\\\[abc]"' <<<"$A" | wc -l)"; is "and that can be done again" 2 "$(grep -oE '\\\\[abc]"' <<<"$Z" | wc -l)"
}
words() {
    new words; for n in alpha.txt alphabet.txt; do echo $n > "$P/words/a/$n"; done
    O=$(T words "go $W\\a" "wait 300" "type alpha" "wait 700" "press Narrow(true" "wait 700" "pick alpha.txt" "type b" "run delete" "done" "say x"); is "Delete right after another letter leaves the old answers alone" "a/alpha.txt a/alphabet.txt " "$(there words)"
}
blocks() {
    new blocks; O=$(T blocks "place home" "wait 900" "set blocks landed" "wait 50" "names" "setup lists" "wait 50" "run home" "names")
    says "the first screen is made again" "names" "$O"
}
gone() {
    new gone; for n in one two; do echo $n > "$P/gone/a/$n.txt"; done; echo x > "$P/gone/b/x.txt"
    O=$(T gone "go $W\\a" "wait 300" "place home" "wait 200" "type This PC" "key alt+25" "wait 400" "names"); says "an answer to words that were left behind does not take the place of a folder" '"one.txt"' "$O"
}
# grab <own folder> <seconds>: another program, a backup for example, has the stash and the tags open while Tide begins.
grab() {
    new "$1"; echo x > "$P/$1/a/x.txt"; echo y > "$P/$1/a/y.txt"; printf '%s\\a\\x.txt\n' "$W" > "$P/$1/store/stash.txt"; printf 'tide-marks 1\ntag=e3aa5c\tAmber\nat=%s\\a\\x.txt\ttag=Amber\n' "$W" > "$P/$1/store/marks.txt"
    powershell -NoProfile -Command "\$f='stash.txt','marks.txt' | %{ [IO.File]::Open('$W\\store\\'+\$_,'Open','Read','None') }; New-Item '$W\\ready' | Out-Null; Start-Sleep $2; \$f | %{ \$_.Close() }" & H=$!
    for _ in $(seq 100); do [ -e "$P/$1/ready" ] && break; sleep 0.1; done
}
held() {
    grab held 8; O=$(T held "go $W\\a" "wait 300" "pick y.txt" "run stash" "wait 100" "say x"); wait $H
    is "a stash that can't be read just now is not written over" "$W\\a\\x.txt" "$(tr -d '\r' < "$P/held/store/stash.txt")"; says "and that is said" "Another program has the file of the stash open" "$O"
}
freed() {
    grab freed 3; T freed "go $W\\a" "wait 5000" "pick x.txt" "run star" "pick y.txt" "run stash" "wait 300" "close" >/dev/null; wait $H
    is "once it can be read, both are in it" "$W\\a\\x.txt $W\\a\\y.txt" "$(tr -d '\r' < "$P/freed/store/stash.txt" | tr '\n' ' ' | sed 's/ $//')"
    M=$(grep 'x.txt' "$P/freed/store/marks.txt"); says "a file keeps its tag" "tag=Amber" "$M"; says "beside its new star" "star" "$M"
}
gone_on() {
    # Moved, and Tide ended, while neither could be read. An unrelated file then gets the old name.
    grab gone_on 16; T gone_on "go $W\\a" "wait 300" "move $W\\a\\x.txt|$W\\c" "done" "wait 200" "pick y.txt" "run stash" "run star" "wait 200" "close" >/dev/null; [ -e "$P/gone_on/ready" ] && kill -0 $H 2>/dev/null && ok "it ended before the other program did" || no "too slow" ""; wait $H
    O=$(T gone_on "go $W\\a" "wait 500" "say x" "close"); is "what was put there is there the next time, and what was moved is followed" "$W\\c\\x.txt $W\\a\\y.txt" "$(tr -d '\r' < "$P/gone_on/store/stash.txt" | tr '\n' ' ' | sed 's/ $//')"; says "and so is the star" "star" "$(grep 'y.txt' "$P/gone_on/store/marks.txt")"; says "and the tag" "$W\\c\\x.txt	tag=Amber" "$(cat "$P/gone_on/store/marks.txt")"; is "nothing is left beside them" "" "$(ls "$P/gone_on/store" | grep more)"
    grab follows 4; T follows "go $W\\a" "wait 300" "move $W\\a\\x.txt|$W\\c" "done" "wait 5000" "pick y.txt" "run stash" "run star" "wait 300" "close" >/dev/null; wait $H
    is "the stash follows what was moved meanwhile" "$W\\c\\x.txt $W\\a\\y.txt" "$(tr -d '\r' < "$P/follows/store/stash.txt" | tr '\n' ' ' | sed 's/ $//')"; says "and so does the tag" "$W\\c\\x.txt	tag=Amber" "$(cat "$P/follows/store/marks.txt")"
}
since() {
    new since; mkdir -p "$P/since/b/Book"; echo x > "$P/since/b/Book/x.txt"
    # Something is put into the folder that was moved, and then the move is taken back.
    ( till '[ -e "$P/since/c/done" ]'; echo later > "$P/since/a/Book/later.txt"; echo > "$P/since/c/later" ) &
    O=$(T since "go $W\\a" "wait 300" "move $W\\b\\Book|$W\\a" "done" "backup $W\\c\\done" "wait $W\\c\\later" "key ctrl+5A" "wait 500" "panel" "key 1b" "wait 200" "undo" "key ctrl+5A" "wait 700" "panel" "key 0D" "done" "undo"); wait
    says "what came in since is asked about" "Something has changed since" "$O"; says "no leaves it as it is, and it can still be undone" 'undo ["Moved Book to a"] redo 0' "$O"
    says "and yes takes it along" 'undo [] redo 1' "$O"; is "all of it is there" "b/Book/later.txt b/Book/x.txt c/done c/later " "$(there since)"
}
kept() {
    # Another program gets hold of the stash, the tags and the settings while Tide is open, and keeps them until after it ended.
    new kept; for n in x y; do echo $n > "$P/kept/a/$n.txt"; done; printf '%s\\a\\x.txt\n' "$W" > "$P/kept/store/stash.txt"; printf 'tide-marks 1\ntag=e3aa5c\tAmber\nat=%s\\a\\x.txt\ttag=Amber\n' "$W" > "$P/kept/store/marks.txt"
    powershell -NoProfile -Command "while (!(Test-Path '$W\\go')) { Start-Sleep -Milliseconds 20 }; \$f='stash.txt','marks.txt','tide.txt' | %{ [IO.File]::Open('$W\\store\\'+\$_,'Open','Read','None') }; New-Item '$W\\c\\ready' | Out-Null; while (!(Test-Path '$W\\end')) { Start-Sleep -Milliseconds 50 }; \$f | %{ \$_.Close() }" & H=$!
    O=$( (sleep 1.2; touch "$P/kept/go") & T kept "go $W\\a" "wait 4000" "move $W\\a\\x.txt|$W\\b" "done" "wait 200" "pick y.txt" "run stash" "run star" "set size 1.3" "wait 300" "say x" "close"); [ -e "$P/kept/c/ready" ] && ok "they were taken while it was open" || no "never taken" ""
    touch "$P/kept/end"; wait $H; echo other > "$P/kept/a/x.txt"
    never "nobody needs to hear of it" "could not be saved" "$O"
    is "the files themselves are as they were" "$W\\a\\x.txt" "$(tr -d '\r' < "$P/kept/store/stash.txt")"
    O=$(T kept "go $W\\c" "wait 500" "press StashHere(false" "done" "wait 200" "pick y.txt" "run star" "wait 200" "close")
    is "the next Tide copies the file that was meant, and not the new one of that name" "x y" "$(cat "$P/kept/c/x.txt" "$P/kept/c/y.txt" | tr '\n' ' ' | sed 's/ $//')"
    M="$(cat "$P/kept/store/marks.txt")"; says "the tag went along" "$W\\b\\x.txt	tag=Amber" "$M"; never "and not to the other one" "$W\\a\\x.txt	tag=Amber" "$M"
}
partly() {
    # Two are deleted, one of them gets a namesake, and only the other one comes back.
    new partly; for n in map other; do echo $n > "$P/partly/a/$n.txt"; done; mkdir "$P/partly/b/Box"; echo in > "$P/partly/b/Box/in.txt"; echo o > "$P/partly/b/o.txt"
    ( till '[ ! -e "$P/partly/a/map.txt" ]'; echo stranger > "$P/partly/a/map.txt"; echo > "$P/partly/c/one"; till '[ ! -e "$P/partly/b/Box" ]'; mkdir "$P/partly/b/Box"; echo stranger > "$P/partly/b/Box/in.txt"; echo > "$P/partly/c/two" ) &
    O=$(T partly "go $W\\b\\Box" "wait 300" "pick in.txt" "run star" "wait 100" "go $W\\a" "wait 300" "pick map.txt" "run star" "wait 100" "key ctrl+41" "run delete" "done" "wait $W\\c\\one" "key ctrl+5A" "done" "wait 200" "say x" "go $W\\b" "wait 300" "key ctrl+41" "run delete" "done" "wait $W\\c\\two" "key ctrl+5A" "done" "wait 200" "say x" "close"); wait
    says "one of two came back" "Put back 1 of 2. Something else has the other names now" "$O"; is "and the stranger was left alone" "stranger other" "$(cat "$P/partly/a/map.txt" "$P/partly/a/other.txt" | tr '\n' ' ' | sed 's/ $//')"
    is "and so was the other one" 2 "$(grep -c 'Put back 1 of 2' <<<"$O")"; is "a star stays with what lies in the bin" 2 "$(grep -c 'star.*gone=' "$P/partly/store/marks.txt")"
}
namesake() {
    # A star belongs to the file, also while that lies in the bin, and never to the next one of that name.
    new namesake; N="late$$.txt"; echo first > "$P/namesake/a/$N"; local M="$P/namesake/store/marks.txt"
    live() { grep -a 'star' "$M" | grep -vc 'gone='; }
    T namesake "go $W\\a" "wait 300" "pick $N" "run star" "wait 100" "run delete" "done" "wait 300" "close" > /dev/null; echo second > "$P/namesake/a/$N"
    O=$(T namesake "go $W\\a" "wait 400" "pick $N" "run delete" "done" "wait 900" "key ctrl+5A" "done" "wait 300" "backup $W\\store\\one" "key ctrl+59" "done" "wait 900" "key ctrl+5A" "done" "wait 300" "say x" "close")
    is "another file of that name came back" second "$(cat "$P/namesake/a/$N")"; is "without the star of the first" 0 "$(live)"
    rm "$P/namesake/a/$N"
    O=$(T namesake "run bin" "wait 2500" "pick $N" "run put-back" "wait 300" "done" "say x" "close"); says "it can be put back" "Put back $N" "$O"
    is "the first one comes back from the bin" first "$(cat "$P/namesake/a/$N")"; is "with its star" 1 "$(live)"
}
across() {
    # From one drive to another nothing that Windows does itself counts as a change. TIDE_OTHER: a folder on another drive.
    [ -d "${TIDE_OTHER:-}" ] || return; new across; X="$(cygpath -u "$TIDE_OTHER")/late-$$"; V="$(cygpath -w "$X")"; mkdir -p "$X" "$P/across/a/Box/In"
    for n in 1 2 3; do echo $n > "$P/across/a/Box/In/$n.txt"; echo $n > "$P/across/a/$n.txt"; done
    for how in put move; do
        O=$(T across "go $W\\a" "wait 300" "$how $W\\a\\Box;$W\\a\\1.txt;$W\\a\\2.txt|$V" "done" "wait 900" "key ctrl+5A" "done" "wait 900" "panel" "say x")
        never "$how to another drive goes back without a question" "panel plan" "$O"; says "$how to another drive goes back" "Undone" "$O"
        is "and all of it" "a/1.txt a/2.txt a/3.txt a/Box/In/1.txt a/Box/In/2.txt a/Box/In/3.txt " "$(there across)"
    done
    rm -rf "${X:?}"
}
open_question() {
    # While somebody reads the question, something else is changed as well.
    new open_question; mkdir "$P/open_question/b/Orders" "$P/open_question/b/Receipts"; for n in Orders Receipts; do echo x > "$P/open_question/b/$n/x.txt"; done; for n in $(seq 9); do mkdir "$P/open_question/b/F$n"; echo $n > "$P/open_question/b/F$n/x.txt"; done
    ( cd "$P/open_question" || exit; till '[ -e c/done ]'; echo later > a/Orders/later.txt; echo > c/later; till '[ -e c/asked ]'; echo later > a/Receipts/later.txt; echo > c/again ) &
    O=$(T open_question "go $W\\a" "wait 300" "put $W\\b\\Orders;$W\\b\\Receipts|$W\\a" "done" "backup $W\\c\\done" "wait $W\\c\\later" "key ctrl+5A" "wait 700" "panel" "backup $W\\c\\asked" "wait $W\\c\\again" "key 0D" "wait 700" "panel" "key 1b" "wait 100" "undo"); wait
    A=$(grep 'panel plan' <<<"$O" | head -1); Z=$(grep 'panel plan' <<<"$O" | tail -1)
    says "the question names what was changed" "Orders -> Recycle Bin" "$A"; never "and only that" "Receipts" "$A"; says "what was changed while it was open is asked about as well" "Orders -> Recycle Bin | Receipts -> Recycle Bin" "$Z"; is "until then nothing goes" "4" "$(ls "$P/open_question/a/"{Orders,Receipts}/* | wc -l)"
    ( cd "$P/open_question" || exit; till '[ -e a/done ]'; for n in 1 2 3 4 5 6 7 8 9; do echo later > "c/F$n/later.txt"; done; echo > a/later ) &
    O=$(T open_question "go $W\\c" "wait 300" "put $(for n in $(seq 9); do printf '%s' "$W\\b\\F$n;"; done | sed 's/;$//')|$W\\c" "done" "backup $W\\a\\done" "wait $W\\a\\later" "key ctrl+5A" "wait 700" "panel" "key 1b"); wait
    is "every one of them is named" 9 "$(grep 'panel plan' <<<"$O" | grep -o 'F[1-9] -> Recycle Bin' | wc -l)"
}
for f in late back colls words blocks gone held freed gone_on since kept partly namesake across open_question; do $f > "$P/$f.out" & done; wait
cat "$P"/*.out; [ -e "$P/bad" ] || echo "all good, $(cat "$P"/*.out | grep -c '^ok') checks"
[ -e "$P/bad" ]; r=$?; rm -rf "${P:?}"; exit $((1 - r))
