<p align="center">
  <img src="../src-tauri/icons/128x128.png" width="96" height="96" alt="FilesViewHub">
</p>

<h1 align="center">FilesViewHub</h1>

<p align="center">
  <strong>Your folders of courses, books, videos and photos, as one catalog you can browse.</strong><br>
  For anyone with years of files on many drives. Tick the folders, and FilesViewHub shows each
  course, book, album, video and day of photos as a card with its cover, searches all of them at
  once, and remembers what is next and what is done. Nothing is imported or copied, and it never
  changes your files.
</p>

<p align="center">
  <a href="https://github.com/fallenfuzz/filesviewhub/releases/latest"><img src="https://img.shields.io/github/v/release/fallenfuzz/filesviewhub?style=flat-square&color=2f6fdb" alt="Release"></a>
  <a href="../LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-2f6fdb?style=flat-square" alt="Licence: GPL 3.0 or later"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-2f6fdb?style=flat-square" alt="Platform: Windows, macOS and Linux">
</p>

<p align="center">
  <a href="https://github.com/fallenfuzz/filesviewhub/releases/latest"><strong>Download</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="../README.md">User guide</a> ·
  <a href="../CONTRIBUTING.md">Contributing</a> ·
  <a href="https://github.com/fallenfuzz/filesviewhub/issues">Issues</a>
</p>

<p align="center">
  <img src="../docs/screenshots/teaser.gif" width="760" alt="FilesViewHub: a shelf of book covers, then a search for night across every Section">
</p>

<p align="center">
  <img src="../docs/screenshots/library.jpg" width="900" alt="The Books Section: covers with page counts and track lengths, the folders on the left">
</p>

<p align="center">
  <sub>Every picture here is from the real app, showing a made-up library.</sub>
</p>

---

## Who it is for

- **Courses you collected and never finished.** Each course is one card with its lessons and
  their lengths, and **Continue** opens the first lesson you have not ticked.
- **Books in several formats on two drives.** A book in PDF, EPUB and DjVu is one card, and a
  Books folder on a second drive can show inside the first.
- **Years of phone photos.** A calendar of years, months and days, and a Review that finds extra
  shots of one moment and copies sent over WhatsApp.
- **Everything else.** Videos, albums and documents on a USB disk, a network share, Dropbox or
  OneDrive, all in one search. A file that is only in the cloud is never downloaded.

## Not another file explorer

Keep your file explorer for files. FilesViewHub shows what the files make up: a course, not 40
videos and their subtitles; a book, not three files with one name; a moment, not 12 shots of it.
Each folder you tick is a Section, and its kind decides what becomes a card. The app guesses the
kind from what is inside, and you can change it for any folder.

## What it does

### Covers it finds by itself

A card's picture comes from the files: a frame of the video, the first page of a PDF or DjVu, the
cover inside an EPUB, a comic or an audio file, the preview an Office file saved. A card shows how
long its videos and tracks run and how many pages its book has.

### Search everything at once

<p align="center">
  <img src="../docs/screenshots/search.jpg" width="820" alt="Results for night: a book, two recipes, a science video, a kids' album and a course">
</p>

One search box covers every Section. Filters narrow the results to videos, books and documents,
or audio.

### Next, In progress, Done

<p align="center">
  <img src="../docs/screenshots/course.jpg" width="820" alt="A course opened: its lessons with their lengths and subtitles, three ticked as watched">
</p>

Mark a card Next or Done; tick the lessons or tracks you finished and the card shows how far you
are. Home lists what is next, what is in progress and what was added or opened lately. A backup of
your marks is one click in Settings.

### Photos by day, and a Review of the shots you do not need

<p align="center">
  <img src="../docs/screenshots/photos.jpg" width="820" alt="Photos: On this day, then every year by month, shaded by how many photos each holds">
</p>

A Photos Section groups pictures and clips into events by the day they were taken: a calendar of
years and months, On this day, and the days of each month.

<p align="center">
  <img src="../docs/screenshots/review.jpg" width="820" alt="Review: five shots of one moment, the sharpest kept and the others marked Not needed">
</p>

Review finds shots of the same moment, copies saved again smaller, screenshots, very dark and
blurred photos, and suggests which to keep. You decide. Only when you press **Move** do the photos
you marked go into a `Not needed` folder, and **Undo** puts them back. Nothing is ever deleted.

### Covers from the web, only when you ask

<p align="center">
  <img src="../docs/screenshots/cover.jpg" width="820" alt="Choose a cover: a picture of your own, or a search of Open Library and FantLab">
</p>

For a book whose files hold no good cover, **Choose a cover…** takes a picture of your own, or
searches Open Library and FantLab with words you can edit. Nothing is sent until you press Search.

### Nothing hidden

<p align="center">
  <img src="../docs/screenshots/what-this-app-does.png" width="820" alt="Settings, What this app does: each file the app keeps, where, and how big">
</p>

**Settings, What this app does** lists everything the app stores, reads, runs and sends, with the
folder each file is in. The app reads your folders and never writes into them. Apart from one
connection WebView2 makes as it starts on Windows, it goes online only for a cover search. It keeps
its data in a `StoredData` folder next to itself, so it is portable and leaves nothing elsewhere.

## Quick start

**Windows 10 and 11**

1. Download `FilesViewHub-<version>-build-<n>-windows.zip` from
   [Releases](https://github.com/fallenfuzz/filesviewhub/releases/latest) and unzip it anywhere you
   can write, for example `Downloads`. Keep the `tools` folder next to `FilesViewHub.exe`.
2. Double-click `FilesViewHub.exe`. The app is not signed yet, so Windows may say "Windows protected
   your PC": click **More info**, then **Run anyway**.
3. Tick the folders you want to see and click **Save and read these folders**.

**Linux (x86_64)**

1. Download `FilesViewHub-<version>-build-<n>-linux-x86_64.AppImage`.
2. `chmod +x FilesViewHub-*.AppImage`, then run it. FFmpeg and PDFium are inside it.

**macOS 13 or later**

1. Download the `.dmg` for your Mac: `macos-arm64` for Apple silicon, `macos-x64` for Intel.
2. Drag the `FilesViewHub` folder into **Applications** and open `FilesViewHub.app` in it. The
   app is not signed yet: the [user guide](../README.md#on-a-mac) says how to open it the first
   time.

The [user guide](../README.md), also in the app under **Settings, Help**, covers everything else.

## Built with

[Tauri 2](https://tauri.app) with a Rust core and a [Svelte](https://svelte.dev) interface.
Thumbnails come from [FFmpeg](https://ffmpeg.org), [PDFium](https://pdfium.googlesource.com/pdfium/)
and [DjVuLibre](https://djvu.sourceforge.net), which ship in the package; **Settings, Licences**
lists every part and its licence.

## Contributing

Issues and pull requests are welcome. Start with [`CONTRIBUTING.md`](../CONTRIBUTING.md): setup, the
one command that checks a change (`node scripts/check.mjs`), and what review looks for. Decisions
and their reasons are in [`decisions/`](../decisions/README.md), the words the code uses in
[`docs/glossary.md`](../docs/glossary.md), and the guide for AI coding agents in
[`AGENTS.md`](../AGENTS.md). To report a security problem, see [`SECURITY.md`](../SECURITY.md).

## Licence

FilesViewHub is free software under the GNU General Public License, version 3 or later
([`LICENSE`](../LICENSE)). It comes with no warranty.
