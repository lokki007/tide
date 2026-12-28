<p align="center"><img src="docs/icon.png" width="96" alt=""></p>
<h1 align="center">Tide</h1>
<p align="center">A fast, quiet file explorer for Windows 11. Free and open source.</p>
<p align="center">
<b><a href="https://github.com/lokki007/tide/releases/latest">Download</a></b> &nbsp;·&nbsp;
<a href="#get-it">How to install</a> &nbsp;·&nbsp;
<a href="#your-files-and-your-privacy">Privacy</a> &nbsp;·&nbsp;
<a href="https://xt3.gumroad.com/l/tide">Leave a tip</a>
</p>

![Tide at work: searching for last week's pictures, two Downloads folders as one, a picture wall, a note, and the light theme](docs/pictures/demo.webp)

One file of 5 MB, written in Rust. No account, no advertising, and it never goes online.

## Why you might like it

- **It finds files as you type.** Every name on the drives of this PC, usually within a few milliseconds. `invoice pdf last week` and `over 1 GB` work too, slips of the finger are forgiven, and `inside: contract` looks into text files.
- **Several folders, one list.** Both Downloads folders together, or screenshots from the PC and the phone. Each folder keeps its own colour, so you see where a file comes from.
- **You see it before you open it.** Pictures, films, music, PDFs, notes, tables, code and zips show up beside the list. Space makes them large.
- **Your hands already know it.** The usual keys, the mouse, the words and the order of the right-click menu are those of Windows Explorer: F2, Backspace, Ctrl+Shift+N, dragging with the right button. [What is different on purpose](docs/on-your-pc.md#not-the-same-as-explorer) fits in a short list.
- **Mistakes can be taken back.** Undo and redo for moving, copying, renaming and deleting, with a list of what was done. When something can't be undone, Tide says so.
- **It looks like your desktop.** Glass in the colours of your wallpaper, or in ten other themes, or in one of your own.

| | |
|---|---|
| ![Two Downloads folders as one collection](docs/pictures/collection.png) | ![The right-click menu](docs/pictures/menu.png) |
| ![A note, set out nicely](docs/pictures/notes.png) | ![A wall of pictures](docs/pictures/wall.png) |

*The files in these pictures are made up.*

<details>
<summary><b>Everything else it does</b></summary>

- **Views:** list and preview, details, columns, two folders side by side, picture wall, timeline, projects, and a slim bar. As many windows as you like; Ctrl+Shift+T brings back one you closed.
- **Files:** rename many at once with a look at the result first, unpack and make zips, turn and resize pictures, copy the text out of a screenshot, put files on a stash and take them along, see which program holds a file.
- **Order:** tags, stars, pinned folders, and searches kept as a collection. Old installers, exact copies and leftover logs in one place, to clear out when you like.
- **Paths:** paste one in any form, with quotes, as a link, from a Linux shell, even to a folder that has moved since.
- **Yours:** drag any edge, change the shortcuts of commands, choose the size of text and lines, light and dark with Windows. Each group of settings goes back with one click.
- **For everyone:** every button by keyboard, a high contrast that follows Windows, no movement when Windows shows none, support for screen readers, and seven languages.
- **For people who write code:** projects with their extra working copies folded away, Git marks, buttons for the terminal and your editor. Can be switched off.

**Keys:** the usual ones of Windows Explorer, and type anywhere to search (or to jump to a name, if you prefer that). Space for a large look, F2 to rename, Ctrl+1 to Ctrl+8 for the views, Ctrl+N for a new window, Ctrl+, for the settings, F1 for all the rest.

</details>

## Get it

1. Download `tide.exe` from the [latest release](https://github.com/lokki007/tide/releases/latest).
2. Open it, and press *Install* when it asks. Tide needs 64-bit Windows 11, and no administrator.

It is then in the Start menu and in the list of installed apps. *Remove* there takes all of it away again, and asks about your settings. You can also say no, and keep it as a single file.

**Windows will warn you the first time** ("Windows protected your PC"): press *More info*, then *Run anyway*. Tide is not signed, because a certificate costs money every year and this is a free project. You can check that the file is the one GitHub built from this code:

```
gh attestation verify tide.exe --repo lokki007/tide
```

or compare its SHA-256 with the one in the release. If in doubt, [build it yourself](CONTRIBUTING.md).

**A new version:** download it and open it. It takes the old one's place and keeps your settings.

**Instead of Windows Explorer?** Only if you want: *Settings, Windows* lets every folder open in Tide, and *Give everything back* undoes it completely. [What it changes on your PC](docs/on-your-pc.md).

## Your files and your privacy

- **Tide never goes online.** There is no network code in it. It knows three web addresses, this project's two pages and the one for tips, and they open in your browser when you press the button.
- **Everything it remembers is on your PC**, in one folder: settings, tags, a list of file names. Reading the words in screenshots is off until you switch it on.
- **Deleting goes to the Recycle Bin**, and Windows asks first when something can't go there. Nothing is ever written over without asking.

How this works, and how to report a problem in private: [SECURITY.md](SECURITY.md).

## What it can't do yet

- Nobody who depends on a screen reader has tried it yet. Please [tell us](https://github.com/lokki007/tide/issues) what is missing.
- The six languages besides English were translated by an AI, and no native speaker has read them. Each is one text file in `crates/app/lang`; corrections are welcome. Search understands phrases such as "last week" in English only.
- Locked archives and a few rare kinds of zip can't be opened, and old `.xls` files can't be shown as a table. For 7z and rar files Tide asks Windows, and a Windows 11 without recent updates can't read those with names in another alphabet.
- It is young. Undo and the Recycle Bin are there for a reason; so are backups.

## Say thanks

Tide is free and stays free, with nothing held back. If it helps you, you can [leave a tip](https://xt3.gumroad.com/l/tide). A star, a good bug report or a corrected translation helps just as much.

## Where the ideas came from

[Smooth](https://github.com/basarersek/smooth) showed how good floating glass can feel on Windows, and [Arke](https://github.com/Koimsurai/Arke), Spacedrive, Files and many others showed what a file explorer can be. All of the code here is Tide's own.

[MIT licence](LICENSE). Parts by others: [THIRD-PARTY.md](THIRD-PARTY.md). Want to help? [CONTRIBUTING.md](CONTRIBUTING.md).
