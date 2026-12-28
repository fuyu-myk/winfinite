# Decisions

## Product

| Topic | Decision |
|---|---|
| Repository | Public from day one |
| Licence | Apache-2.0. No direct copyleft dependencies. MPL-2.0 is allowed only for indirect dependencies, each listed in `deny.toml`. |
| Hotkey | Alt+Space by default, configurable. No keyboard hook. Clashes are detected and another key is offered. |
| Everything | Optional backend, off by default once the built-in index is available |
| First-run theme | Dark, translucent, rounded |
| Service idle timeout | 5 minutes, adjustable, with an always-on option |
| Filters | All documented filters work. `ext:`, `kind:`, `in:` and `size:` are suggested first. |
| Filter input | Typed and clickable. Typing a filter creates a chip. |
| Apps and files | One list. An app ranks first when the match is equally good. |
| Actions | Open, reveal in Explorer, copy path, open terminal here, run as administrator |
| Preview pane | Not in v1 |
| Noisy folders | `node_modules`, `target`, `.git` and `Windows` rank lower and are never hidden |
| Text matching | Case-insensitive. Full-width and half-width forms match. Kana folding is a setting, off by default. |
| Drives | Fixed NTFS drives. Others are opt-in. |
| Shared PCs | Permission filtering is always on |
| Windows toggles | Opt-in, with preview and undo |
| Island | On by default, with a switch in the settings. Visible on the desktop, hidden while a program is in front. |
| Widgets | Off until switched on, each on its own. Clock, calendar, music, timer and battery. |
| Dock | Replaces the taskbar. Off by default, starts with Windows while it is on. |
| Clipboard history | Off until switched on. In memory, only pinned entries are saved. |
| Notifications | Off until switched on. Without a package or a certificate. |
| Lyrics | From a folder. Online only if switched on, and never for what plays in a browser. |

## One pass over the file table

Names, sizes and dates come from reading the NTFS file table directly. Listing names through the
change journal first looked faster at the start, but only because the table was already cached.
Measured on GitHub Windows Server 2025 runners with 1.39 million files on `C:`, each on a fresh
machine:

| Method | Cold | Warm |
| --- | --- | --- |
| File table: names, sizes and dates | 8.2 s, 8.2 s | 3.2 s, 4.7 s |
| Journal enumeration: names only | 33.9 s, 35.8 s | 2.8 s, 3.0 s |
| Folder walk | 323 s (once) | |

Windows writes the file table with a delay, so a scan also repeats the last 16 MB of the change
journal. The folder walk is only used for drives without a change journal.

## Renderer

The software renderer is the default. The GPU renderer is a build option (`--features gpu`).
Measured hidden in the background on Windows Server 2025:

| Renderer | Private memory | Working set |
| --- | --- | --- |
| Software | 14 to 15 MB | 45 to 47 MB |
| GPU | 61 to 65 MB | 87 to 89 MB |

The target is 60 MB. On these machines, which have no graphics card, the first opening after a start
takes 30 to 75 ms with the software renderer. With the GPU renderer it takes 0.3 to 0.9 s, and once
took more than 6 s. Later openings are equally fast.

The island uses the software renderer too. Time between pictures while it moves, on GitHub's machines
without a graphics card (median, and processor time for each picture):

| Machine, scaling | Bars on the pill | Panel opening | Search with a full list |
| --- | --- | --- | --- |
| x64, 100 % | 15.8 ms, 0.5 ms | 15.8 ms, 0.4 ms | 15.8 ms, 9.0 ms |
| x64, 200 % | 15.9 ms, 0.8 ms | 15.9 ms, 2.1 ms | 19.5 ms, 14.6 ms |
| ARM, 100 % | 15.9 ms, 0.7 ms | 15.8 ms, 1.4 ms | 15.8 ms, 7.8 ms |
| ARM, 200 % | 21.2 ms, 0.9 ms | 15.7 ms, 1.5 ms | 16.0 ms, 11.1 ms |

Panels keep up with the screen. A full result list is too heavy to move at 200 %, so the pill grows
into the empty search field and results appear at their full size. Real graphics cards and screens
faster than 60 Hz haven't been measured.

## The island's window

One transparent window of a fixed size stays at the top of the screen, and the shape moves inside it.
A window region keeps the rest open to clicks. Moving or resizing the window for every picture would
depend on when Windows gets to it.

Nothing is loaded into Explorer or other programs. Windows reports which window is in front, and the
music comes from its media controls.

## The pages of the island

What goes on decides which page a click opens: music, a timer, a reminder. Without any of them it is
the overview. Opening by hovering is a switch, because the island sits where people pass by on their
way to a title bar.

Everything that listens, watches or asks runs only for pages that are shown, and the bars only while
someone can see them and music plays.

The bars compare each tone with the loudest one of the last seconds, so quiet and loud music look
alike. Windows hands over the sound before its volume and mute are applied.
It stays in memory for less than a fifth of a second.

The clipboard history needs a click before it starts. It lives in memory. Pinned entries are
encrypted with the key of the Windows account. Copies are skipped if they carry one of the marks that
password managers and Windows itself use for private content. The marks are checked twice, because
Windows removes a mark that was only promised when its program ends.

The clipboard is read 200 ms after it changed. Reading it at once kept .NET programs from copying: 32
of 40 tries failed, and none of 80 since then.

The file shelf remembers paths. Whether a file was moved or copied is up to the program that takes
it, so the shelf looks again afterwards. Files are dragged on a thread of their own, because Explorer
answers only when it is done with them, including its questions. A helper passes on the release of the
button and Escape, which are lost otherwise.

The shelf notices drags by the window to which OLE gives the mouse. That is undocumented, but needs no
mouse hook.

Notifications are read without a package. Windows 11 25H2 and Windows Server 2025 allow that. A package
brings no question to the person and no switch of its own, and asking for its change event crashes
Windows' notification service on 25H2. So a certificate would only add risk. WinFinite looks every 2
seconds, and less often when there are many:

| Notifications | Processor (of one) |
| --- | --- |
| None | 0.1 % |
| 50 | 2 % |

Lyrics are the only reason for a connection. They are off at first, and the switch says what is sent
and to whom. A file in the chosen folder always wins, so nothing is asked for it.

LRCLIB asks programs for their name and a homepage. Only the name is sent.

## The dock and the taskbar

The dock sets Windows' own auto-hide and hides the taskbar's windows. Auto-hide alone would let it
slide up, and hiding alone would keep its part of the screen. How it was is saved first. A second
process waits for WinFinite to end in any way and puts it back. Explorer shows its taskbar again at
times, and an event tells the dock, so nothing is polled. Nothing is loaded into Explorer.

The icons beside the clock belong to Explorer, so the arrow shows the real taskbar for a moment.

Processor time (of one processor) and private memory on GitHub's machines, without a graphics card:

| Dock | Processor | Memory |
| --- | --- | --- |
| At rest | 0.0 % | 9 MB |
| At rest, with icons that grow | 0.0 % | 12 MB |
| The second process | not measured | 2 MB |

While icons grow, each picture takes 1.5 to 1.7 ms of processor time.

## The widgets' windows

Each widget is a small window of its own behind all programs. It never takes the keyboard.

Win+D doesn't minimise them. It raises the desktop above them, which Windows calls `WorkerW` or, since
Windows 11 24H2, `Progman`. An ordinary window can't pass it, but one that was topmost for a moment
can. So the widgets do that when the desktop comes to the front above them, and return to the bottom
when it goes back. Making them children of the desktop window would also work, but then a hang in
WinFinite could freeze Explorer.

If the desktop has the keyboard already, Windows 11 24H2 reports no change of focus for Win+D. Only
the order of Explorer's windows changes, so that is watched too.

A place is saved with the free area of its screen and the scale. After either changes, a widget keeps
its distance to the nearer edges. If it would cover another one there, it moves to a free place until
the old screen is back.

Bars that move with the music rest while a program is in front.

Processor time (of one processor) and private memory on GitHub's machines, without a graphics card:

| On the desktop | Processor | Memory |
| --- | --- | --- |
| Five widgets at rest | 0.0 % | 7 MB |
| Five widgets, with music and a running timer | 0.5 % | 8 MB |
| Five widgets and the island, with a running timer | 0.3 % | 10 to 12 MB |

Opening the island takes 0.4 to 0.5 ms of processor time for each picture with five widgets, and
0.2 ms without.

## Who sees which results

The service asks Windows to open every folder above a result as the person who searches, relative
to a drive handle of its own and without following links. Drive letters can lead somewhere else for
each person.

| Drive | Listed by | Checked by |
| --- | --- | --- |
| NTFS with a change journal | File table | File id |
| NTFS without one | File id | Path, and the folder there must have the id that was listed |
| FAT, FAT32 and exFAT | Path | Path |

FAT and exFAT have no permissions, so nothing on them is private. Every other file system is
refused. ReFS has permissions, but its file ids are longer than the index can hold.

Listing by id means that swapping a folder for a link while the service works shows nothing new.
An index that was saved earlier is only searched after it caught up with the journal.

User folders and folders named in the search are checked before anything is searched. Those found to
be hidden later are left out of the next pass, and only visible results decide whether to look for
similar names. Each logon session gets one search at a time.

## Removing personal data

The uninstaller runs as administrator and doesn't touch files that a user can change. The program
itself deletes settings and undoes changes to Windows, with the rights of the person they belong to.

## Releases

A tag builds the installer on GitHub and creates a draft with checksums and a build attestation.
Publishing it is a manual step. The page with third-party licences is made on a separate machine,
because its generator is a program from someone else.
