# WinFinite

A keyboard launcher for Windows 11 that searches every file name on the machine as you type. Written in Rust, with no WebView, telemetry or accounts.

> In development. There is no release yet.

![The launcher with results for "report"](docs/images/launcher.png)

Press **Alt+Space**, type, press Enter.

| Key | Action |
|---|---|
| Enter | Open |
| Ctrl+Enter | Show in Explorer |
| Ctrl+Shift+Enter | Run as administrator |
| Ctrl+C | Copy the path |
| Ctrl+T | Open a terminal here |
| Ctrl+, | Settings |
| Esc | Clear, then close |

## Island

A small pill at the top of the desktop shows the time, the battery, the music that is playing, a timer and reminders that are due. Its accent colour comes from your wallpaper. It leaves while a program is in front. Alt+Space still opens the search then, and timers and reminders show for a moment.

A click opens its pages:

![The pages for the clipboard, files, notifications and reminders](docs/images/island.png)

| Page | What it does |
|---|---|
| Overview | Shows the tiles you choose, or those of the pages you open most. The pencil changes them |
| Music | Cover, player, position, volume, and bars that follow the sound however loud it is. Lyrics if you switch them on |
| Clipboard | Keeps what you copy. Search it, filter it by kind, pin it, or click it to copy it again. Off until you switch it on |
| File shelf | Holds files until you need them elsewhere. It comes out when you drag files from Explorer or the desktop. Take one or all of them, as a copy or a move |
| Notifications | Shows what other programs tell you, removes one or all, and opens the program behind one. Off until you switch it on |
| Reminders | Type `call mum 6pm`, `rent on friday` or `tea in 5 min`. The calendar marks days with reminders. Click the month to jump to another |
| Timer | Counts down |

| Do this | To |
|---|---|
| Click the pill | Open what goes on, or the overview |
| Click elsewhere, or Esc | Close it |
| Click the small circle beside it | Switch to the second activity |
| Pull the pill down, or Alt+Space | Search |
| Right-click the pill | Hide the music or the timer |

Settings, Island chooses the pages, opens the island as soon as the mouse rests on it, and turns it off. The launcher then opens in a window of its own.

## Dock

A bar of your own in place of the Windows taskbar, with Start, search, your programs, the battery and the time. Switch it on under Settings, Dock. WinFinite then also starts when you sign in. You can change the size of the icons, the edge, the colours, what is shown and more.

![The dock with Start, search, three programs and the time](docs/images/dock.png)

The Windows taskbar comes back when you switch the dock off, quit or uninstall WinFinite, and also if WinFinite crashes.

| Do this | To |
|---|---|
| Click a program | Start it, bring it to the front or minimise it |
| Middle-click it | Open another window |
| Right-click it | Pin it, close it, or open the settings |
| Drag a pinned program | Change the order |
| Click the arrow | Show the Windows taskbar for a moment, with the icons beside its clock |
| Click the time | Open Windows' notifications and calendar |

Programs show how many notifications they have while the island shows notifications.

## Widgets

A clock, a calendar, music, a timer and the battery can stay on the desktop, behind your programs. Switch on the ones you want under Settings, Widgets. Win+D shows them.

| Do this | To |
|---|---|
| Drag a widget | Move it. It lines up with the others and the edges of the screen |
| Right-click it | Remove it, or open the settings |

## Search

```
annual report                both terms, any order
"annual report"              exact phrase
ext:pdf,docx                 any of these extensions
kind:image                   image, video, audio, document, code, archive, folder, app
in:downloads                 known folder, or a full path such as in:"D:\Work Files"
size:>100mb                  also <, >=, <= and 10mb..1gb
modified:week                today, yesterday, week, month, year, or 2026-12-01..2026-12-25
-draft   -ext:tmp            exclude
```

Different filters combine with AND. Values inside one filter combine with OR. `mb` means 1024 x 1024 bytes. `week`, `month` and `year` cover the last 7, 30 and 365 days, including today.

Only names are searched, never the contents of files.

## Themes

![The same search in the themes Daylight, Slate, Paper and Terminal](docs/images/themes.png)

A theme is one TOML file with a surface (acrylic, mica, transparent or flat), colours, corners, text and layout. Change it on the settings page with a live preview, or save the file while the launcher is open. Themes live in `%LOCALAPPDATA%\WinFinite\themes`. Colours and opacity are adjusted where text would be hard to read.

```toml
base = "midnight"
name = "Sunset"
opacity = 0.8

[colors]
accent = "#f2a65a"
```

## Install

Installers will appear under [Releases](https://github.com/fuyu-myk/winfinite/releases). They need Windows 11 and administrator rights.

The installer isn't signed, so SmartScreen warns about an unknown publisher. Check where the file came from before you choose "Run anyway":

```bash
gh attestation verify winfinite-0.2.0-x64-setup.exe --repo fuyu-myk/winfinite
```

Uninstalling removes the programs, the service and its index. Your settings, themes, history and any changes to Windows stay. To remove them too, first use the button at the end of Settings, General.

Something doesn't work? This checks everything WinFinite needs, in PowerShell:

```powershell
& "$env:ProgramFiles\WinFinite\winfinite.exe" doctor
```

## Quieter Windows

The settings page can hide the search box on the taskbar, turn off web results in Windows search and hide Windows' own Widgets on the taskbar. All of it is off until you choose it. Each switch shows the exact change first and can restore the previous value.

## Speed

Measured on GitHub's Windows Server 2025 machines, which have no graphics card, with 1.4 million files. Not measured on an ordinary PC yet.

| | Measured | Goal |
|---|---|---|
| Hotkey to a window that takes typing | 31 to 43 ms, 95 % within 62 ms | 100 ms |
| Key to file results on the screen | **79 to 110 ms, 95 % within 123 ms** | 50 ms |
| Service stopped to first results | 0.3 to 0.4 s | 1 s |
| New file to searchable | 0.8 to 1.6 s | 2 s |
| Memory of the service | 133 MB, or about 95 MB per million files | 120 MB per million files |
| Memory of the service when idle | none, it has exited | none |
| Memory of the hidden launcher | 14 to 15 MB | 60 MB |
| Processor time of the hidden launcher | 0 ms in 15 s | about none |

Showing results misses its goal there. Looking at the screen takes 15 to 30 ms on such a machine and is included in that number.

The first index of the 1.4 million files takes 8 to 14 s. Searching a million names in memory takes 0.5 to 8 ms on an Apple M-series Mac (goal: 20 ms).

## Security

Reading the NTFS file table needs high privileges. A separate service does that, and the launcher runs without them.

- The service starts when you open the launcher and exits after 5 minutes without a search. **It has high privileges for as long as it runs**, not only during a search. You can change the time or keep it running.
- It opens drives for reading only.
- Programs can only ask it to search and for its status, over a local pipe that refuses network connections. Messages, results, connections and time are limited.
- Results only contain files in folders that the person asking could browse themselves. A file you could open directly but not find by browsing stays hidden.
- Ordinary users can start the service. They can't stop it, change it or read its index.
- A search takes longer the more names match, including names the person can't see. The folders below `Users` are left out from the start, but for other private folders someone patient could work out names from the time that many searches take.
- Files are opened through the Windows shell. Nothing runs as administrator unless you press Ctrl+Shift+Enter.

## Privacy

WinFinite connects to the internet for one thing, and only if you switch it on: the lyrics of the current song. It then sends the title, artist, album and length to [LRCLIB](https://lrclib.net), which also sees your internet address, as every website does. Nothing is sent about what plays in a browser, because that can be any video. Lyrics from your own `.lrc` files need no connection.

The index stays in `%ProgramData%\WinFinite`, where only administrators can read it. Settings and the list of things you opened stay in `%LOCALAPPDATA%\WinFinite`. You can turn the list off and clear it. The service log contains counts, times and errors, never searches or file names.

The island and the widgets read the current song from Windows' own media controls and don't store it. While the bars on the music page are visible, WinFinite listens to what the speakers play, never to a microphone, and keeps none of it.

The clipboard history stays in memory and is gone when WinFinite quits. Only pinned entries are saved, encrypted for your Windows account. Copies that a password manager marks as private are left out. The file shelf stores where the files are, not what is in them.

While notifications are switched on, WinFinite reads the program, title, text and time of those that Windows holds. They stay in memory and are never saved, logged or sent. Removing one in the island also removes it in Windows. This needs no special rights: Windows lets every program you run read them, unless you turn that off for all of them under Settings, Privacy & security, Notifications.

## Known limits

- Fixed NTFS drives only, unless you add others. Drives without a change journal are listed every 10 minutes, so changes on them appear late. That goes for FAT, exFAT and many second drives. ReFS drives (such as a Dev Drive) aren't supported.
- A file with several hard links is listed under one of its names.
- A USB drive that you add can't be ejected while the service runs.
- Windows protects the setting for its own Widgets on current versions of Windows 11, so WinFinite can't change it there.
- The island and the widgets take no colour from a wallpaper on a server, because reading it would mean connecting there.
- Music comes from programs that report it to Windows. Others don't show up.
- The calendar shows the month, not your appointments.
- A reminder that came due while the computer was off or asleep shows when it is back.
- The clipboard history doesn't include formatting. Two copies within a fifth of a second count as one.
- Clicking a notification opens its program, not the message.
- The dock is only on the main screen. It doesn't show when a program asks for attention, and it can't control windows of programs that run as administrator.
- Widgets can be used by touch, but only moved with a mouse or touchpad.
- With Everything as the source, full-width and half-width forms match only partly.

## Everything

If you use [Everything](https://www.voidtools.com), WinFinite can search with it instead of its own index. Choose it under Settings, Files.

## Build

Needs Rust 1.96 or newer.

```bash
cargo build --release
```

Everything except the Windows integration also builds and runs on macOS, against sample data or a folder of your choice.

## Licence

Apache-2.0. See [LICENSE](LICENSE).
