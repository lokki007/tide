# What Tide changes on your PC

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
