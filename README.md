# WinFinite

A keyboard launcher for Windows 11 that searches every file name on the machine as you type. Written in Rust, with no WebView, telemetry or accounts.

> In development. There is no release yet.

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

## Build

Needs Rust 1.96 or newer.

```bash
cargo build --release
```

Everything except the Windows integration also builds and runs on macOS, against sample data or a folder of your choice.

## Licence

Apache-2.0. See [LICENSE](LICENSE).
