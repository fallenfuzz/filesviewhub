# The player reads files through its own scheme and docks at the foot of the window

Checked on Linux on 2026-12-14: WebKitGTK 2.52 plays no media from a custom scheme, `media:`
and Tauri's `asset:` alike, with every GStreamer plugin there (WebKit bug 146351, fixed in
WebKit's main branch on 2026-12-11). The player plays on Linux once the AppImage is built with a
WebKitGTK that has the fix (#38).

## Context

`decisions/2026/12/13/video-and-audio-play-inside-the-app.md` decided that Video and Audio play
in a player inside the app, served by Tauri's asset protocol scoped to the Checked folders. Building
it (#36) answered the checks that record left open, and needed a place for the player, the places
that start it, and a way to keep FilesViewHub as a program in Settings, Programs.

## Investigation

Checked on Windows 11 with WebView2, from the dev app, on 2026-12-14.

- Tauri's asset scope (2.12) has no way to take a folder back: `forbid_directory` wins over every
  allow for the life of the app, so a folder unchecked and checked again would never play until a
  restart. Its protocol also needs the `http-range` crate, and answers a request with no `Range`
  by reading the whole file into memory.
- Tauri's `asset` protocol is a custom scheme like any other in wry on every system, so an
  app's own scheme with the same answers plays the same way.
- Every media request WebView2 made carried `Range`. Its media element needs no
  `Access-Control-Allow-Origin`; the app's scheme sends none, so the page cannot read the bytes.
- WebView2 raised error 4 for a file missing at open and error 2 for a drive gone mid-play. Over a
  network drive, Windows' WebDAV client gave the start of a file from its cache after its server
  was gone, and refuses files over 50 MB (os error 223).
- WebView2 played MP4 (H.264 and HEVC on a PC with the HEVC decoder), MKV and MP3; AVI (MPEG-4
  Part 2) and WMA raised error 4. A 4K H.264 file at 40 Mbit/s played from a network drive for
  46 s with 2 frames dropped and no wait.
- WebView2 keeps media responses in its HTTP cache unless told not to.

## Decision

- The `media:` scheme (`media.rs`) serves the player's files. A path passes the check `open`
  uses (`checked_file`) against the Sections read now, so the scope follows checks, unchecks and
  Drives coming back with no list to keep; the result for the last path is kept while the
  Sections stay the same, and each request still walks its links. A file only in the cloud is
  served only once the person agreed to download it. Only Video and Audio types are served,
  one range of at most 2 MB per answer, a request with no `Range` included, with `no-store`. CSP
  allows it in `media-src` only. No crate is added.
- The player docks at the foot of the main window: a bar with its controls and, for a video, a
  small picture above it, so the catalog stays in use while it plays. One button makes the picture
  fill the window with the Work's lessons or tracks beside it. A start closes the Work dialog.
- A click on a file of a type that plays in the app starts it, from a card, the Work dialog, In
  progress, Recently opened or a file row. In a Work, the queue is its lessons or tracks in the
  Work dialog's order, one per Tick key, from the one clicked; any other file plays alone.
- When the player gives up (an error, no picture, no frame once a second has played, or 20 s
  stalled), it asks the core why. A read that failed or hangs in the scheme, a drive away or a
  file gone says so and opens nothing; a file that reads opens in the system's program with a
  toast that offers to keep its type there, but only after the person's own start: after a stall,
  a network error or an item started by itself, the toast offers the program instead. The log
  keeps the reason.
- FilesViewHub is a program in Settings, Programs for each Video and Audio type, the default on
  Windows and Linux. It is never written into `open_with`; choosing it removes the type's program
  there, and the system's program picked where the player is the default is kept in `plays`. An
  older app reads no program for the type and opens it in the system's program. The person's own
  program, when FilesViewHub plays a type, is the system's program.
- In a Work that takes Ticks, the next item starts by itself, up to three in a row with no click
  or key from the person; the fourth waits, paused, for Play. A switch in the player and in
  Settings, Programs (`play_next` in settings.json) turns it off.

## Risks

- A drive's cache can make a gone file look readable to the core; the scheme's failed or hung
  reads and the web view's network error cover the cases seen, not every cache.
- A file only in the cloud is asked about once, as `open` asks, then read by the player as it
  plays.
- An app older than the player, given the same settings.json, drops `plays` and `play_next` when
  it saves; the newer app then plays every type again.

## Alternatives considered

- Tauri's asset protocol, as decided: a folder unchecked stays readable, and one checked again
  stays refused, until a restart.
- The player over the catalog, or in the Work dialog: closing it stops the sound, and an audiobook
  cannot play while the person browses. Its own window: a second window's state and messages for
  every position and Tick. The three were prototyped; the person picked the docked one.
- `FilesViewHub` as a value in `open_with`: an older app would say the program is not installed.
