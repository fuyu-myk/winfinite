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
| Taskbar or status bar | Later goal. The theme lives in its own crate so it can be reused. |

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
