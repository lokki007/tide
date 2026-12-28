# Security

## Report a problem

Please use **[Report a vulnerability](https://github.com/lokki007/tide/security/advisories/new)**. Only the maintainer sees it. Please don't open a public issue for something that could harm people. This is a free project by one person: expect an answer within about a week, and a fix as soon as there is one. Only the newest version gets fixes.

## What Tide promises

- **No network.** Tide has no code that sends or fetches anything. Three addresses open in your browser when you press a button: two pages of this project, and the page for tips. Opening a folder on a network drive is Windows' work and does use the network. A path to another computer that you paste only waits in the bar until you press Enter, and shortcuts are shown without asking the place they point to.
- **No administrator rights**, and no service or driver.
- **Nothing in Windows changes** until you ask for it. *Install* copies the program to `%LOCALAPPDATA%\Programs\Tide`, and makes one line in your Start menu and one in `Software\Microsoft\Windows\CurrentVersion\Uninstall`; *Remove* takes all of it back. What you switch on in the settings lies under `HKEY_CURRENT_USER`: `Software\Classes\Directory\shell`, `Software\Classes\Drive\shell` and one key under `Software\Classes\CLSID` (Win+E) for opening folders, and the value `Tide` in `Software\Microsoft\Windows\CurrentVersion\Run` for starting. *Give everything back* removes it, and puts back what was there before Tide. While folders open in Tide, it also watches for new Explorer windows: it reads which folder they show, closes them and shows that folder itself. Zip files, the Control Panel and the like stay in Explorer.
- **File work is done by Windows.** Copy, move and delete go through the same shell functions Explorer uses. Deleting asks for the Recycle Bin. When something can't go there, Windows asks you first, and Tide says so when it was deleted for good. Renaming, and undoing a rename or a move, use the plain Windows function for it, told never to replace a file that is there.
- **Names are only names.** Explorer, terminals and editors that you open from Tide get the folder as one single argument, so that no part of a name is taken for a command. Programs are started by their full path. A program that a search put first by itself starts only when you press Enter twice; one that you chose, with the arrow keys or the mouse, opens like any file.
- **Parts of Windows are loaded from Windows.** A DLL that lies beside `tide.exe` in your downloads is not loaded; every release is tried with a false one planted for each part that is used.
- **Its own files may be broken.** Settings and the list of file names are checked when they are read; what makes no sense is thrown away. A settings file from somebody else shows what it would change first, and can only name folders on drives of this PC.
- **Two programs may be started to read something**, both without a window and by their full path. Windows' own `tar.exe` reads archives other than zip: it gets an open file and never a name, writes nothing to the disk, may use only so much memory, and ends with Tide. `git.exe`, if you have it, tells what changed in a folder, only after you switch that on: nothing that a project's settings name is started, and it may not go online.
- **Unpacking stays in its folder.** Names that lead out of it, links, and archives that would grow without end are refused. The archive itself stays where it is.
- **Links in notes.** A web address opens in your browser, after you were asked. A link to a file on this PC only shows that file in Tide and opens nothing; one that leads to another computer is not followed. Pictures in notes are not fetched.
- **Tidying only happens when you ask for it**, shows what it will do first, and can be undone.

## Good to know

- `%LOCALAPPDATA%\Tide` holds your settings, with pinned folders and collections; the folders you opened last and how you sorted them (can be switched off); your tags, stars and stash; the **names** of the files on your fixed drives, not their content; if you switched it on, the text found in screenshots; for the glass, sometimes a copy of your desktop picture (`wallpaper.jpg`); and, if Tide ever fell over, one line about where (`last-crash.txt`). It is as private as your Windows account, and not encrypted. That matters if one of your drives is: its file **names** are then kept on the drive Windows is on. *Settings, Privacy* can forget the text and the folders you opened.
- Previews and thumbnails come from Windows and the programs you installed for them, just as in Explorer: films and music through Media Foundation, PDFs through the reader built into Windows. A broken file can upset one of those. Zips, tables, notes and code are read by Tide itself.
- Programs that read the screen out can see and press what is in the window. Windows lets every program of yours do that with every window.
- *Say which AI agent made a file* (off at first) reads the records Claude Code and Codex keep in your user folder. It only shows them to you.
- The program is not signed. Every release is built by GitHub from the code you see here, with a checksum and an [attestation](https://docs.github.com/actions/security-guides/using-artifact-attestations-to-establish-provenance-for-builds): `gh attestation verify tide.exe --repo lokki007/tide`.
