# Tide on your PC

## Installing

Open `tide.exe`. After a short tour it asks whether to stay on this PC. *Install* does three things, for your user only and without an administrator:

| What | Where |
|---|---|
| A copy of the program | `%LOCALAPPDATA%\Programs\Tide` |
| A line in the Start menu | Your own Start menu |
| A line in the list of installed apps | Your own part of the registry |

You can throw the download away afterwards. If you say no, Tide stays a single file that you open when you need it. *Settings, Windows* has the same button.

**Updating** is the same step: open the newer `tide.exe`. It takes the old one's place and keeps your settings.

## In place of Windows Explorer

Folders stay with Explorer until you switch something on in **Settings, Windows**:

| Switch | What it does | Where |
|---|---|---|
| Every folder opens in Tide | Folders from the desktop and other programs, and Win+E. Explorer windows that other programs open are closed, and Tide shows the same folder. Hold Shift to keep Explorer | Your own part of the registry |
| Start with Windows | Tide waits by the clock | The same |
| Slide down with a key | A window comes down from the top of the screen | Only while Tide runs |

The first two install Tide as well, so that nothing breaks when you tidy up your downloads. **Give everything back** in the same place takes them away again, and puts back what another program had set there before. Explorer itself is never changed.

## Not the same as Explorer

- **Shift+Delete** moves to the Recycle Bin as well. Windows asks when something can't go there.
- **Replacing** a file, after Windows asked, puts another one in its place. Its tags, its star and its spot in the stash don't go to the new one. When another program writes over a file, that counts as saving it, and they stay.
- **Pins** follow a folder that you move or rename in Tide. When it was joined with another one, the pin stays with the place, and shows whatever folder is there next.
- **Typing** searches everywhere. *Settings, Files* can make it jump to a name in the folder instead.
- **Ctrl+T** opens a new window; Tide has no tabs. **Ctrl+D** puts files on the stash; Delete deletes.
- **F2 with several files** shows all the new names before anything happens.

The key of every command can be changed in *Settings, Shortcuts*. A few that move around, such as Enter and Backspace, stay as they are.

**Undo has limits.** It can't bring back what Windows replaced after you said yes, or what was deleted for good. A file that may be another one by now is left alone. And on drives without short file names, a very long name can't go to the Recycle Bin, so undoing a copy with such a name asks before it deletes. Tide tells you each time.

## Removing

In Windows' *Settings, Apps, Installed apps*, or in Tide's own *Settings, Windows*: **Remove Tide**. It gives the folders back to Windows, removes the program with both lines, and asks whether your settings, tags and collections go too. Your own files are never touched. If you keep the settings, they wait in `%LOCALAPPDATA%\Tide` for the next time.

For scripts: `tide.exe --uninstall --quiet` keeps the settings.

**If folders don't open any more** (for instance because the program was deleted by hand while the switch was on): download Tide again, open it, and press *Give everything back*. Without Tide, open PowerShell from the Start menu and paste:

```
"Directory","Drive" | % { reg delete "HKCU\Software\Classes\$_\shell" /ve /f; reg delete "HKCU\Software\Classes\$_\shell\tide" /f }
reg delete "HKCU\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}" /f
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v Tide /f
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tide" /f
```
