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

## File names first, sizes and dates second

Names come from the journal enumeration, sizes and dates from a second pass over the file table.
Measured on a GitHub Windows Server 2025 runner with 1.39 million files on `C:`:

| Method | Time |
| --- | --- |
| Journal enumeration, names only | 8.6 s |
| File table pass afterwards, sizes and dates | 6.0 s |
| File table alone, everything at once | 11.9 s |
| Folder walk | 323 s |

Reading everything at once is 2.7 s faster in total, but makes the first search wait 3.3 s longer.
The folder walk is only used for drives without a change journal.
