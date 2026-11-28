# Fling manual test checklist

Run this on a real Android device and a real Windows PC. Automated browser
screenshots and loopback tests do **not** cover OS permissions, touch hardware,
SAF/MediaStore or Windows drive enumeration.

Record each row as `pass`, `fail` (with the error) or `blocked` (with why).
Use a copy of this table in the stage report; do not mark unrun rows as passed.

## Device and build

| Check | Result | Notes |
|---|---|---|
| Android APK installs and starts |  | Build host has no Android SDK/NDK. |
| Windows installer builds and starts |  | Windows toolchain/WebView2 not available here. |
| App works with Wi-Fi off (hotspot only) |  | Needs two physical devices. |
| No network traffic beyond the peer |  | Capture with a proxy if possible. |

## Files — browsing

| Check | Result | Notes |
|---|---|---|
| Internal Storage opens and lists folders |  | |
| SD card / removable volume appears and opens |  | Android: SAF volume; Windows: drive letters. |
| Downloads, DCIM, Documents, WhatsApp, Screenshots quick links open |  | |
| Breadcrumb navigates up two levels correctly |  | |
| Back button returns through visited folders |  | |
| List/grid toggle keeps the current folder |  | |
| Sort by name, date, size and type reverses correctly |  | |
| Search filters only the current folder |  | |
| Hidden-files toggle reveals dot files |  | |
| Scrolling past 80 rows loads the next page |  | Auto-load stops at 160; use Load more after that. |
| Folder row shows an item count |  | |
| 10,000-file folder stays responsive |  | Browser record: `docs/reports/files-perf.json`. |

## Files — visuals and previews

| Check | Result | Notes |
|---|---|---|
| Image row shows a real photo thumbnail |  | Real shell uses Tauri asset URLs; no file bytes in JS. |
| Video row shows a video thumbnail |  | |
| Audio row shows album art |  | Album-art extraction is not implemented; expect a generic art tile. |
| PDF/Office/text/archive/APK/code icons are distinct |  | |
| Tapping an image opens the in-app image preview |  | |
| Tapping a video plays it in-app |  | Linux WebKit codec support may limit formats. |
| Tapping audio plays it in-app |  | |
| Tapping a PDF shows it (or opens the viewer) |  | Asset URL/iframe policy depends on the webview. |
| Tapping a text/code file shows readable content |  | Real shell currently shows a placeholder, not bytes. |
| Open in system viewer launches the OS app |  | `xdg-open`, `open`, or `explorer` depending on OS. |

## Selection, trays and sending

| Check | Result | Notes |
|---|---|---|
| Long-press (≈0.5 s) enters multi-select |  | Haptics only where `navigator.vibrate` exists. |
| Tapping more rows adds/removes them |  | |
| Select all and Invert act on the visible filtered list |  | |
| Selection tray survives switching Apps/Photos/Videos/Music/Files |  | |
| Tray shows count and total size |  | |
| Context menu: Open, Preview, Send, Share, Copy path, Details |  | Share currently copies the path. |
| Sending files reaches the peer with names and bytes intact |  | |
| Sending a whole folder preserves its structure |  | |
| Cancelled/failed send leaves selection available |  | |
| Dropped desktop files appear in the tray |  | Browser drop has names/sizes only; native paths come from the shell. |

## Platform notes

- **Android 11+ scoped storage:** `Android/data` is normally blocked. Fling
  lists the folder but it can be empty. Use the system picker/SAF for files
  there. MediaStore integration is scaffolded in `plugins/android`, not
  compiled here.
- **Windows:** drives and the user profile should appear through
  `list_roots`; this code path is `#[cfg(windows)]` and was not compiled on
  this host.
- **No bytes through JavaScript:** listing commands return metadata only.
  Previews use Tauri asset URLs; the transfer engine reads paths natively.
