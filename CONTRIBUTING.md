# Working on Tide

## Build

You need Windows 11, [Rust](https://rustup.rs) and the C++ build tools with a Windows SDK (Rust's installer offers them).

```
cargo build --release
target\release\tide.exe
```

`TIDE_STORE=C:\some\folder` gives a test its own settings and list of files, so that yours stay as they are.

## Where things are

| | |
|---|---|
| `crates/find` | What a person waits for, built to be fast: the list of all names, search, reading folders and putting them in order, projects, making sense of pasted paths. |
| `crates/core` | What else needs no window, built to be small: archives, tables, notes, the notes in pictures, new names. All of `crates/find` is found through it. |
| `crates/app/src/main.rs` | Windows, keys, the icon by the clock, dragging. |
| `app.rs` | What is on screen and what a click does. |
| `view.rs`, `set.rs` | Drawing it: everything, and the settings. |
| `work.rs` | The threads that read, so that a window never waits. |
| `shell.rs` | Copy, move, rename, delete, undo: all through Windows. |
| `takeover.rs`, `install.rs` | The only places that write to the registry: opening folders, and being installed. |
| `fun.rs` | The small movements when something was done. |
| `prefs.rs`, `colls.rs` | Settings and collections. |
| `gfx.rs` | Direct2D and the glass. |
| `menu.rs`, `panel.rs`, `cmds.rs` | The right-click menu, the panels that ask something, and every command with its key. |

## Checks

```
cargo test --release
bash tools/check-files.sh <scratch folder> <any 32-bit .bmp>
bash tools/check-views.sh <scratch folder> <any 32-bit .bmp>
bash tools/check-more.sh  <scratch folder> <any 32-bit .bmp>
bash tools/check-late.sh  <scratch folder> <any 32-bit .bmp>
python tools/check-planted.py <empty scratch folder>
python tools/check-features.py <scratch folder>
python tools/check-install.py <scratch folder>         # with a corner of the registry of its own
python tools/check-reader.py  <empty scratch folder>   # needs: pip install comtypes
python tools/check-window.py  <empty scratch folder>   # opens a real window for a few seconds
```

The scripts drive the real program without a window (`--still`) and look at the disk after each step. They need a second drive; `check-files.sh` says which.

Pictures for the README come from a made-up PC, never from a real one:

```
python tools/make-world.py <empty folder>
python tools/take-pictures.py <the same folder> docs/pictures
```

## What to keep

- Never go online.
- Never change Windows without a switch the person pressed, and always be able to take it back.
- Never delete past the Recycle Bin without Windows asking.
- Never wait for a disk while drawing.
- Few parts from others. A new one needs a good reason.
- Words a grandparent understands.

Small, clear changes are the easiest to take. For something large, please open an issue first. What you send in comes under the [MIT licence](LICENSE).
