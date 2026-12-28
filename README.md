<p align="center"><img src="docs/icon.png" width="96" alt=""></p>
<h1 align="center">Tide</h1>
<p align="center">A fast, good-looking file explorer for Windows 11. Free and open source.</p>

![The first screen: what just came in, one list for all downloads, and screenshots](docs/pictures/home.png)

One small program, written in Rust. No account, no advertising, no installer, nothing sent anywhere.

## What it does

- **Finds files as you type.** Every name on the drives of this PC, usually in a few milliseconds. "pdf from last week", "over 1 GB" and "March 2025" work too, slips of the finger are forgiven, and `inside: invoice` looks into text files.
- **Collections.** Show several folders as one: both Downloads folders, or screenshots from the PC and the phone. Every folder has its own colour, so you see where a file comes from.
- **A preview you can size.** Pictures, films, music, PDFs, notes, tables, code, zips and fonts beside the list. Films never start by themselves. Turn the wheel to come closer, press Space for a large look, Ctrl+F to find a word, or copy the text out of a screenshot.
- **Unpack, zip, turn, resize, compare.** Pictures and texts side by side, copies in another size, and zips without another program.
- **Eight views.** List and preview, details, columns, two folders side by side, a picture wall, a timeline, projects, and a slim bar.
- **As many windows as you like**, and Ctrl+Shift+T brings back one you closed.
- **Pull any edge.** The side bar, the preview, the columns, the text and the line height can all be sized, and Tide remembers it.
- **Marks of your own.** Tags, stars, notes, colours for folders, pins under headings.
- **Settings you can read.** Eleven themes or one of your own, light and dark with Windows, glass, corners, spacing, movement, your own shortcuts. Each group can be put back with one click.
- **For everyone.** Every button by keyboard, a high contrast that follows Windows, support for screen readers, and seven languages.
- **Many names at once**, with a look at the result first.
- **Undo and redo** for moving, copying, renaming and deleting, with a list of what was done.
- **Paste any path**: with quotes, as a link, from a Linux shell, even one to a folder that has moved since.

| | |
|---|---|
| ![Two download folders as one collection](docs/pictures/collection.png) | ![A picture wall](docs/pictures/wall.png) |
| ![The settings, with nine themes](docs/pictures/settings.png) | ![The light theme](docs/pictures/light.png) |

*The files in these pictures are made up.*

## Get it

1. Download `tide.exe` from the [latest release](https://github.com/lokki007/tide/releases/latest).
2. Put it where you like, and open it. Tide needs 64-bit Windows 11.

**Windows will warn you the first time** ("Windows protected your PC"). Tide is not signed: a certificate costs money every year, and this is a free project. You can check that the file is the one GitHub built from this code:

```
gh attestation verify tide.exe --repo lokki007/tide
```

or compare its SHA-256 with the one in the release. If in doubt, [build it yourself](CONTRIBUTING.md).

**A new version:** download it and open it. If Tide opens your folders, the new one takes the old one's place and keeps your settings. Tide does not look for new versions by itself, because it never goes online.

## What it changes on your PC

Nothing, until you switch it on in **Settings, Windows**:

| Switch | What it does | Where |
|---|---|---|
| Every folder opens in Tide | Folders from the desktop and other programs, and Win+E. Explorer windows that other programs open are closed, and Tide shows the same folder. Hold Shift to keep Explorer | Your own user's part of the registry |
| Start with Windows | Tide waits by the clock | The same |
| Slide down with a key | A window comes down from the top of the screen | Only while Tide runs |

The first two put a copy of the program in `%LOCALAPPDATA%\Programs\Tide`, so that nothing breaks when you tidy up your downloads.

**Give everything back** in the same place takes all of it away again, and puts back what another program had set there before. Explorer itself is never changed, and Tide never asks for administrator rights.

**If folders don't open any more** (for instance because `tide.exe` was deleted by hand while the switch was on): download Tide again, open it, and press *Give everything back*. Without Tide, open PowerShell from the Start menu and paste:

```
"Directory","Drive" | % { reg delete "HKCU\Software\Classes\$_\shell" /ve /f; reg delete "HKCU\Software\Classes\$_\shell\tide" /f }
reg delete "HKCU\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}" /f
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v Tide /f
```

To remove Tide: press *Give everything back*, quit it from the icon by the clock, and delete `tide.exe` and the folders `%LOCALAPPDATA%\Tide` and `%LOCALAPPDATA%\Programs\Tide`.

## Your files and your privacy

- **Tide never goes online.** There is no network code in it. The only web addresses it knows are this project's pages, and they open in your browser when you press the button.
- It keeps your settings, tags and notes, a list of file names and the text it read in screenshots in `%LOCALAPPDATA%\Tide`. Reading screenshots is **off** until you switch it on, and Windows' own reader does it on your PC. Switch it off, and the text is deleted.
- Deleting goes to the Recycle Bin, and Windows asks first when something can't go there. Windows does the copying, moving and deleting, and asks before it writes over anything. Renaming never writes over another file.
- How all of this works, and how to report a problem in private: [SECURITY.md](SECURITY.md).

## What it can't do yet

- Support for screen readers is new. Every list, button and setting has a name and tells its changes, but nobody who depends on one has tried it yet. The text in the preview is read as a whole, not line by line. Please [tell us](https://github.com/lokki007/tide/issues) what is missing.
- German, Spanish, French, Italian, Dutch and Portuguese were translated by an AI, and no native speaker has read them yet. Corrections are welcome: each language is one text file in `crates/app/lang`. What you type into the search ("last week", "over 1 GB") is understood in English only.
- Locked archives and a few rare kinds of zip can't be opened, nor can `.xls` files be shown as a table.
- It is young. Undo and the Recycle Bin are there for a reason; so are backups.

## Keys

Type anywhere to search. Space for a large look, F2 to rename, Ctrl+1 to Ctrl+8 for the views, Ctrl+N for a new window, Ctrl+, for the settings, F1 for all the rest.

## Thanks

[Smooth](https://github.com/basarersek/smooth) showed how good floating glass can feel on Windows, and [Arke](https://github.com/Koimsurai/Arke), Spacedrive, Files and many others showed what a file explorer can be. Ideas came from them; all of the code here is Tide's own.

## Licence

[MIT](LICENSE). The parts by others that go into the program are listed in [THIRD-PARTY.md](THIRD-PARTY.md).
