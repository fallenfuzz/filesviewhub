# Video and audio play inside the app; books stay in the person's program

Its part on serving the files is superseded on 2026-12-14 by
`decisions/2026/12/14/the-player-reads-files-through-its-own-scheme.md`: the app's own `media:`
scheme serves them, since Tauri's asset scope cannot take a folder back. The player is built (#36).

The build and its detailed rules: #36 (the player), #37 (resume and
Ticks), #38 (Linux), #39 (macOS).

## Context

Every file opens in the person's own program
(`decisions/2026/10/05/filesviewhub-is-a-tauri-app-shipped-portable.md`), so the app never knows
where a person stopped, and resume (#7) could only read what VLC or mpv keeps. A player inside the
app knows the position, so resume, time left and Ticks follow from playing. The app is for anyone's
library, so what plays must hold on Windows, macOS and Linux with files it has never seen.

## Investigation

- In a large real library most video is mp4 (about a quarter of a sample HEVC), most audio mp3,
  most books PDF; mkv, avi, ts, wma and opus are a few percent.
- The system web views (primary sources, 2026-12-13) all play MP4 with H.264 and AAC, MP3, M4A and
  WAV; WebKitGTK only with the right GStreamer plugins. HEVC needs a decoder on Windows, else the
  sound plays over a black picture with no error. MKV plays in Chromium 145 but not on macOS; AVI
  and WMA play nowhere on Windows or macOS.
- Tauri's asset protocol serves range requests and, from Tauri 2.11, plays on Linux; a custom
  scheme plays no media on WebKitGTK. The AppImage can carry its own GStreamer plugins
  (`bundleMediaFramework`). macOS has an open report of videos stopping (tauri-apps/tauri#7355).
- A file that cannot play raises `error`, or shows a video width of 0 or no frame drawn; a gone
  drive can raise the same codes.
- A PDF reader that knows the page needs pdf.js or a reader drawn with pdfium; WebView2's own PDF
  viewer gives the page no way to read it.

## Decision

- Video and audio files play in a player inside the app; books open in the person's program.
- The player tries every Video and Audio type, with no list of what plays. A file it cannot play
  opens in the person's program with a toast; a file on a gone drive says so and opens nothing.
- Settings, Programs offers FilesViewHub for each Video and Audio type, the default on Windows and
  Linux where the person picked no program. macOS keeps the person's program until seeking is
  checked on a Mac (#39).
- Files are served by Tauri's asset protocol, scoped to the Checked folders, in CSP `media-src`
  only. The Linux AppImage carries a checked set of GStreamer plugins, listed with their licences
  in its notices and on "What this app does" (#38). No new crate or npm package.
- Where the person stopped is a new field of the Work record, `marks.json` version 4
  (`decisions/2026/12/13/marks-keep-one-record-per-work.md`): per item, the file, the position,
  its size and when it was set. A later finish or a Tick wins over an older position, on merge and
  carry too. A position alone makes no Orphaned Mark.
- Reaching the end of an item, by playing or seeking, sets its Tick in a Work that takes Ticks. A
  Mark is never set by itself (`decisions/2026/09/29/ticks-offer-the-mark-never-set-it.md`).
- A Work with a position and no Done Mark is In progress; Remove from In progress clears it.
- In a Work that takes Ticks, the next item starts by itself, stopping after three items with no
  input from the person; a switch turns it off, on by default.
- Photos and Files not on a card play inside but keep no position and set no Tick.
- Resume from VLC or mpv (#7 part 2) is dropped.
- When built, the same commits add supersede notes to the records named above and change the
  glossary's Tick, Work record, Work progress and In progress.

## Risks

- A type the web view cannot play (AVI, WMA, TS on Windows; HEVC with no decoder) flashes the
  player before it falls back, on each click, until the person switches the type in Settings.
- HEVC that passes the first checks may play on with a black picture.
- A half-watched Work renamed outside the app loses its position.
- The Linux plugins are frozen decoders, updated only with a new AppImage, and their licences are
  not yet checked; if gst-libav cannot ship, H.264 and AAC on Linux fall back. The security advisor
  reviews them before the player ships.
- An app older than this one refuses `marks.json` version 4.

## Alternatives considered

- Read VLC's or mpv's position (#7 part 2): no player, but resume for two players only and no
  Ticks from playing.
- A fixed list of types that play inside: wrong on some system for most types.
- Ask `canPlayType` with the codec first: no flash, but file details would have to keep codecs.
- A PDF reader now: larger than the player; PDF resume is its own later decision.
- Bundle libmpv: plays everything, but a native video surface on three systems and a large binary.
- Use the Linux system's own plugins: what plays would differ on each machine.
- Play on to the next item with no limit: an audiobook left on overnight ticks every track.
