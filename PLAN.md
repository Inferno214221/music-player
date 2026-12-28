# Music Player: Plan

A fully offline, personal music player in Rust for a local, CD-ripped collection. It favours control over ease of use. It replaces an earlier prototype, which is only in the git history. See [Reuse from the prototype](#reuse-from-the-prototype).

Items marked **(proposed)** are suggestions that have not been explicitly confirmed.

## Rules

- `./music` is the real collection. Don't change it, or recommend changes to it, unless asked.
- The application never writes inside a library's directory, except in its `.music-player` directory (see [Storage](#storage)). Only the application itself changes that directory.
- Milestones 1 to 8 and 10 to 18 have been approved so far, and all are done. Milestone 9 was discarded. Milestone 19 was started 2026-12-17, but isn't done. Later ones haven't been approved.

## Library

- A library is all the music the app has access to, and maps one to one to a directory.
- The layout is `Artist/Album/file`. Formats are FLAC and MP3, and WAV from milestone 14.
- The app has no knowledge of symlinks: paths are used as seen and never canonicalised.
- MusicBrainz IDs are not used.
- Rescans happen when a library is opened and on request. Each is a full rebuild, with no incremental scanning.
- Only one library is open at a time.
- The app knows a list of libraries, which the user manages on the library selection screen (see [Library selection](#library-selection)). The last library open is reopened at startup. Until milestone 11, the library is hardcoded as `./music`.
- The scanner skips every directory whose name starts with `.`, including the library's `.music-player` directory, and doesn't report them.

### Identity and metadata

- Tracks, albums and artists are identified by path relative to the library root: `Artist/Album/file`, `Artist/Album` and `Artist`.
- Directory names can differ from titles (`Oasis/(What_s the Story) Morning Glory_`), because special characters are replaced. Names come from tags, and directories locate artwork and tracklists.
- Artist grouping uses Album Artist. The Artist field, which can have several values, is for display only.
- Two directories with the same Album Artist and title are separate albums. They, and several titles in one directory, are reported by the scanner.
- Track number 0 is valid, and is used for hidden tracks.
- `DATE` may be missing. It is left empty rather than filled from `ORIGINALDATE`, which is the date of the original release.
- Tags must allow multiple values (`RELEASETYPE`, `ARTISTS`) and dates of `YYYY`, `YYYY-MM`, `YYYY-MM-DD` or none.
- FLAC tags are read as Vorbis comments, not through lofty's generic `Tag`, which merges `ORIGINALDATE` and `ORIGINALYEAR`. MP3s use the generic `Tag`. WAVs use only their ID3v2 chunk, also as a generic `Tag`, as RIFF INFO has no Album Artist.

### Scan problems

Problems are reported without stopping the scan. Only an unreadable library root or a database error fails it, leaving the previous rows.

- A track is skipped if it can't be read, or doesn't have exactly one title, album, Album Artist and artist. A missing artist falls back to the Album Artist, without a report (2026-12-10), but several are still refused.
- Any other single-valued tag is left empty if its value can't be used.
- If tracks disagree on the details of their album or artist, the first track by path is used.
- A tracklist entry that isn't a track in the album is skipped.
- Directories without tracks, misplaced files and directories, unreadable paths and names that aren't UTF-8 are also reported. Until milestone 19, missing default tracklists were too.

### Tracklists

- Each album may have several `.m3u` tracklists. The default has the same name as the album's directory, not its release title.
- Entries are the names of files in the album's directory.
- The default may omit tracks, such as bonus or hidden tracks. Those tracks are still in the library.
- Artists and other overarching modes use each album's default tracklist.

### Order

1. Artists alphabetically, by sort name if present, ignoring the case of ASCII letters.
2. Albums chronologically: original date, else release date. Ties by title.
3. Tracks by disc, then track number.

Missing dates and numbers come first, and any remaining ties are by path. Ordering is done in SQL.

### Artwork

- Album covers, plus artist mugs, backgrounds stylised names and icons, all from local files.
- The files are `cover.jpg` for albums, and `mug.jpg`, `bg.jpg`, `text.png` and `icon.png` for artists. `logo.png` isn't used.
- From milestone 19, an album may also have its own `bg.jpg`, which its page shows in place of the artist's.
- From milestone 14, each `.jpg` may be a `.png` of the same name instead, such as `cover.png`. With both, the `.jpg` is used, without a report. `text.png` and `icon.png` are only PNGs.
- Stylised name and icon fall back to each other, before the placeholder. Until milestone 19, mug also fell back to icon, but now it goes straight to the placeholder.
- Any image can be missing, wherever it is used, and gets a placeholder for now.
- Images are served to the webview by a Dioxus asset handler. It runs on the UI thread, so files are read with `spawn_blocking`.
- Paths leaving the library are refused by looking at the path alone, because canonicalising would break symlinked albums.
- Playlists' images are served by the same handler, from the `playlists` directory in the library's `.music-player` directory.

## Storage

Each library's files are in a `.music-player` directory within it, so they move with the library. The app's shared files are in its own data directory:

```
<library>/.music-player/
  library.sqlite    rebuildable from files
  history.sqlite    permanent
  state.sqlite      queue, playback position, last tab and how the grids are sorted
  playlists/*.m3u   Lists and Sets together
  queries/*.sql

$XDG_DATA_HOME/music-player/
  app.sqlite        known libraries and their names, the last library open, volume and the interface's shared settings
  covers/           the embedded cover given to MPRIS
```

- `$XDG_DATA_HOME` falls back to `~/.local/share` **(proposed)**.
- Until milestone 11, everything is in `./data/<library>/`, ignored by git, where `<library>` is the name of the library's directory.
- Playlists, sets, queries, history, the queue, the playback position, the last tab and how the grids are sorted belong to a specific library. Everything else is shared between libraries: volume, window geometry, the sidebar's width, whether the queue is expanded and the cover source. The last tab and the sorts were shared at first, until 2026-12-07.
- A library is known by the path to its root, made absolute but not canonicalised. If it is moved, it is added again from its new location, and its files come with it.
- Opening a library creates its `.music-player` directory if required, but never its root.
- Playlist and set entries are relative to the library root.
- History refers to tracks by path only. Identifiers must therefore survive `library.sqlite` being rebuilt.
- Tracks, albums, artists and tracklists are identified by relative paths, as text, rather than row numbers. The columns are `track_path`, `album_dir`, `artist_dir` and `tracklist_path`.
- Each kind of path has its own type in Rust, such as `TrackPath`, `AlbumDir` and `ArtistDir`.

### SQL model

The library's schema is `src/library/schema.sql`. Those of `history.sqlite` and `state.sqlite` are their migrations, in `migrations/`.

- As simple as possible, because users query it directly. Most queries should need zero to two joins.
- Three primary tables: `track`, `album` and `artist`. Each holds as much of its own information as possible.
- Linking tables exist only where required, such as for tracklists, and are optional to join.
- `track` has `album_dir` and `artist_dir`, and `album` has `artist_dir`.
- Fields with genuinely separate values use a linking table, such as `RELEASETYPE` for albums, and `ARTISTS` and `PERFORMER` for tracks. Their order isn't kept.
- The single-valued `ARTIST` tag stays on `track` as display text.
- `artist` is the primary table. It contains only album artists, with all of their details.
- `track_artist` is the per-track table, from `ARTISTS`. It links tracks to artist names, stored as text with no other details.
- History is separate, in a single `history` table with one row per play. There is no view over it.
- `track_performer` is the per-track table, from `PERFORMER`. When reading tags, each value is split on `;`, then the role, a final bracketed group which can contain others, is removed from each name. Names are trimmed, and repeats on the same track are merged. `Erwan Castex (Rone) (electronic instruments)` becomes `Erwan Castex (Rone)`.
- Tables are `STRICT`, and dates are text. Otherwise SQLite would turn a date of only a year into a number.
- `sort_name` is never empty, and artwork columns hold paths.
- `album.track_count` is the number of tracks in the album's default tracklist, or of every track if it doesn't have one.
- `state.sqlite` has a `setting` table of names and text values, for choices made in the interface. Values that can't be read fall back to a default. In milestone 11, the table and the volume move to `app.sqlite`. Existing values are dropped, so each setting resets to its default once. The volume is saved in the same table, as `volume`, by the player core through a connection of its own. Later, `state.sqlite` gained a `setting` table again, of the same name and columns, for the library's own choices: the last tab and the sorts, which were dropped from `app.sqlite`.

### Database creation

- `library.sqlite` has no migrations. It is created from `library.sql`, included at compile time, and recreated if its `PRAGMA user_version` differs. The version is a hash of `library.sql`, calculated at compile time, so any edit to it counts. A rescan deletes and reinserts every row in one transaction.
- Before the first release, each database's migrations were squashed into one (2026-12-07), which kept the version of the first, so databases that had run the old ones have nothing to run.
- `history.sqlite`, `state.sqlite` and `app.sqlite` use Diesel migrations, embedded at compile time and run at startup. A saved queue therefore survives changes to its schema.
- The `table!` definitions come from the Diesel CLI, run on each database. Patch files override the types of some columns, such as `duration_ms` as `BigInt` and `is_default` as `Bool`. Each database has its own `diesel.toml`, which has its command, so that migrating one can't overwrite another's definitions. Joins between databases are declared by hand.
- `state.sqlite` doesn't check its kinds of item or modifier, because SQLite would need the table rebuilt to add one.

## Playback model

### Play and Enqueue

- **`Play`**: a single playable item (a track).
- **`Enqueue`**: anything that yields `Play` items, including tracks, albums, artists, playlists, sets and queries.
- **Modifiers** are `Enqueue` items wrapping another, such as `Shuffled(Artist("The Strokes"))`. They nest, and the order of nesting matters. Limits on track count and duration would have followed the same pattern, but were discarded with milestone 9.
- `Shuffled` works on individual tracks. Its order is stored, so "previous" and a restart keep it.
- In code, `Enqueue` and `Modifier` are enums. `Play` is a track with the details of its album and album artist, which are shared between tracks.
- An album without a default tracklist yields all of its tracks. Items without tracks aren't queued.

### Queue

- Holds `Enqueue` items intact and draws tracks from them as required.
- All metadata is read eagerly, so every track in the queue is visible in advance. Only audio data is lazy.
- An entry is an `Enqueue` item plus a cursor, with `peek`, `advance` and `back`.
- Can be edited anywhere or cleared. Played entries remain.
- "Previous" steps back through the queue, including within an entry. It doesn't use history.
- (changed 2026-12-22) Individual tracks can be changed only after "decompose", which replaces an entry with its tracks. A `Shuffled` entry decomposes in shuffled order.
- Since 2026-12-22, a track can also be removed from an entry, which stays the same entry, with the same item, holding the rest of its tracks. Entries' tracks were already saved, so it's restored without the track. Removing an entry's only track removes the entry. Removing the current track moves on to the one after, which may be the next entry's first, as removing the current entry does. Otherwise, "decompose" is still how an entry's tracks are changed, such as reordering them. A `Shuffled` entry decomposes in shuffled order.
- Playlists, sets and queries are read or run when queued, then held. They don't update unless re-queued. Other `Enqueue` items are resolved the same way.
- Shuffle order is fixed when queued.
- Held values are saved, so a restart doesn't re-read them.
- Queue and position are restored after a restart, paused. Only paths are saved, so tracks that are no longer in the library are dropped and the user is notified. If the current track is one, the next becomes current.
- If a queued file is missing or can't be decoded, the track is skipped and the user is notified. "Previous" keeps going back instead, then goes forward if nothing earlier can be played.
- Removing the current entry moves on immediately, and clearing the queue stops playback.
- Inserting, moving or decomposing entries doesn't change the current track.
- After the last track, nothing is current. "Previous" returns to it, and an entry added to the end becomes current without playing by itself.
- Whenever nothing is current, such as when the queue is empty, the first track of what is added next becomes current, wherever it is added, without playing by itself.
- An entry that is reached again starts from its first track, or its last when going back.
- "Stop" pauses at the start of the track. Changing track while paused stays paused.

### Audio

- The audio file is read into memory shortly before it plays and doesn't change while playing. The current and next files are held.
- The next track is peeked early, and the cursor advances only at the track boundary. This allows gapless playback while the queue is edited.
- Playback should be accurate, but not necessarily bit-perfect.
- The next track can be replaced by clearing and appending to rodio's queue, which doesn't affect the current track. The queue signals when a track ends.
- rodio's `Player` isn't used, and this decision is confirmed. The next track has to be replaced without affecting the current one, but `Player::clear` removes both and waits, `skip_one` skips the current one, and the queue inside `Player` is private. Pausing, stopping, position and volume are implemented over rodio's queue instead.
- `Player` also seeks the playing decoder on the audio thread. Instead, seeking replaces the current source with another decoder of the same file in memory, starting at the position. The decoder is created on the core's thread, so nothing slow runs on the audio thread.
- Jumping to a track starts a new queue, which has its first track appended before it is added to the mixer. Otherwise, the first samples are converted from the wrong format.
- To avoid buffer underruns, which were reported now and then (2026-12-07): cpal plays through PipeWire when it's running, rather than through its ALSA plugin, and its audio thread asks rtkit for real-time priority, over D-Bus. The buffer is rodio's default, about 50 ms. A 4096-frame buffer was tried, but PipeWire refused it, as it was beyond the server's `clock.max-quantum`, often 2048 frames, so it was dropped (2026-12-07).
- Output is fixed at 44.1 kHz, the CD rate, to begin with. Tracks at other rates are resampled before they are queued.
- A decoder is wrapped to report a single span. Otherwise, rodio starts its resampler again for each packet, which stretches the audio.
- If the next track is withdrawn too late, because it has already started, the core moves on to it before editing the queue.
- Volume can be changed, by the slider and MPRIS. Full volume leaves samples unchanged. Samples are multiplied by its cube, because loudness is perceived roughly logarithmically.
- Volume is saved with the playback position, in `state.sqlite` until milestone 11 and then in `app.sqlite`, so it is written whenever the position is, including at shutdown, but not on every change. It starts at the saved value, or full if none is saved. A `--volume` argument, a percentage, replaces it for that launch.

### History

- A permanent record of what actually played, separate from the queue and changed only at the back.
- A track is recorded when its position reaches a configurable number of seconds, 30 by default. Seeking past the threshold counts.
- Finishing a track shorter than the threshold counts.
- Each playthrough is recorded at most once. A playthrough lasts from a track becoming current until another track does, or its entry repeats it. Playing A, B, A records A twice, but seeking back and forth within A records it once. A restart continues the same playthrough.
- Entries for tracks not in the library are hidden but never removed, so they reappear if the file returns. They are hidden when converting from SQL, both when reading the history and when running a query, and the user is notified.
- History can be browsed, queued from and queried with SQL.

## Playlists, sets and queries

- In the interface, the two kinds of playlist are called **Lists** and **Sets**, and "Playlists" means both.
- **List**: an ordered list of tracks. Other `Enqueue` items are decomposed when added.
- Missing entries in playlists and sets are never queued, because their metadata isn't available. Files are never rewritten automatically to remove them.
- **Set**: a deduplicated list of tracks in library order. Stored as `.m3u`, sorted and deduplicated on load. Other `Enqueue` items are decomposed when added. Missing entries are written at the end, sorted by path.
- Lists and Sets are in the same directory, so they can't share a name. Names whose file names match ignoring case are refused too, so that the files also work on other operating systems.
- A playlist can't be changed between a List and a Set. Instead, a new one can be made, and the original added to it.
- A playlist's file name is its name, with each of `*:<>?|"/.` replaced by `_`. The name itself is stored in the file, as `#PLAYLIST:`, and falls back to the file name if missing.
- A Set's file says that it is one, with the custom directive `#PLAYLISTTYPE:Set`, whose value ignores case. Any other file is a List, and Lists don't need the directive, though `List` is accepted. Any other value is read as a List, with a warning when the playlist is queued or its page is opened.
- A queued playlist is read as whichever kind its file is then.
- Lists and Sets are separate `Enqueue` items, as Queries will be.
- A playlist may have an image, picked in the interface and copied next to its file, with the same name. It may be a JPEG, PNG, WebP or SVG. Renaming or deleting the playlist does the same to its image.
- Deleting a playlist removes its file and image permanently.
- **Query**: a saved, read-only `.sql` file, queued as one `Enqueue` item. It can read the library and history.
  - All rows are the same type, decided by the smallest identifying column present: Track, then Album, then Artist.
  - Identifying columns are `track_path`, `album_dir` and `artist_dir`, with the same names as foreign keys.
  - Row order and duplicates are kept. A missing or null identifier is an error.
  - A query with no rows yields no items, and has no type.
  - Queries use their own connection, opened with `mode=ro`, with history attached and an SQLite authorizer that allows only reading. `mode=ro` alone isn't enough, because a query could attach and write another file.
  - Only the first statement of a query runs. The rest is ignored.
  - Within SQL, the `history` table includes tracks that aren't in the library. They are left out when rows are converted to items and the user is notified, so a `LIMIT` can yield fewer items than it allows.

## Interface

- Desktop GUI, with Dioxus. Linux only.
- Media keys are required, through MPRIS.
- MPRIS publishes the title, artist, length, track and disc numbers, album title, Album Artist and cover of the current track. The cover is a `file://` URL.
- The app's arguments are `[--library <dir>] [--volume <percent>] [--clear] [--shuffle] [path]...`, where a path is an artist, album, track or tracklist to add to the queue. They come from the headless version, which the GUI replaced, and apply at startup. They are kept for now, but should be reconsidered.
- `--library` opens that library instead of the last one, adding it to the list if it is new. The other arguments apply to whichever library opens. Paths with no library to open are an error **(proposed)**, as is a `--library` that can't be opened, since it was asked for. Otherwise, with no library to open, the library selection screen is shown.
- The app exits without dropping anything, so the player core is shut down explicitly when the event loop ends, to save its position.
- The interface uses the system's interface font (2026-12-12), through CSS's `menu` keyword, which WebKitGTK fills from GTK's font setting. `system-ui` and `sans-serif` give fontconfig's default instead. The keyword's size is replaced by the usual one.

- Settings described below as saved in `state.sqlite` move to `app.sqlite` in milestone 11, except the last tab and how the grids are sorted, which stay with the library.

### Library selection

- Shown at startup only when no library is to be reopened: on first launch, or when the app was last closed with no library open. It's also shown, with an error notice, when the last library can't be reopened, such as when its drive isn't mounted. That library stays the last one open, so it's tried again at the next startup.
- Shown in place of the sidebar and the content area, so nothing can be played while it's shown.
- Lists the known libraries, by their name and path **(proposed)**, ordered by path.
- Each library has a name, which the user can change. It's kept in `app.sqlite`, beside the library's root, so it's lost if the library is removed or moved. Without one, it's the name of the library's directory. Names don't have to be unique, as paths tell libraries apart.
- A library is renamed only from the selection screen, with a popup like a playlist's, from a Rename button (`document-edit`) shown with Remove and Delete. Renaming it to an empty name calls it by its directory's name again, which the empty field shows. Opening a library keeps its name.
- The open library's name is shown in the window's title, as "Music Player – <name>". Without a library open, the title is "Music Player". It was also shown in the settings row, but that was dropped (2026-12-07), as the title has it.
- **Add Library**, an icon-only action using `list-add`, styled like an album page's and just to the right of the screen's title, picks a directory with the system's file picker and opens it. A directory that already has a `.music-player` directory brings its files with it.
- **Open**: selecting a library's row opens it, rescanning it. While it's scanned, the screen says so.
- **Remove** and **Delete** are icon-only buttons on each row, shown while it's hovered, using `list-remove` and `edit-delete`.
- **Remove** forgets a library, leaving its `.music-player` directory.
- **Delete** forgets a library and deletes its `.music-player` directory, after asking for confirmation **(proposed)**. Nothing else in the library is touched.
- A library that can't be opened, such as one whose directory is missing or can't be written to, stays in the list, and the error is shown **(proposed)**.

### Closing a library

- A Close Library button in the settings row, after the cover toggle, stops playback, saves the queue and returns to the library selection screen. It's icon-only, using `folder` (approved 2026-12-07).
- With no library open, the tray and MPRIS show that nothing is playing, as they do with an empty queue.
- Quitting with no library open means the selection screen is shown at the next startup.

### Rescanning

- A Rescan button in the settings row, just right of Close Library, rebuilds `library.sqlite` from the library's files, as opening it does. It's icon-only, using `view-refresh`, like a query's Reload, and is disabled while a rescan runs. An information notice says when it's done.
- Playback carries on, as the queue holds what it read. Afterwards, the content area is made again, so every page reads the library again, staying on the same page, and a playlist open in the sidebar is read again.
- Every scan's problems, whether from Rescan or opening a library, including at startup, are shown as a warning notice each, starting "Scan:", as well as printed.

### Layout

Taken from whiteboard sketches. These describe layout and behaviour, not exact designs.

- The window is a **sidebar** on the left, the same on every page, and a **content area** on the right, which changes as the user navigates.
- The sidebar is resized by dragging its edge, from 360 px up to half the window. Its width is saved in `state.sqlite` when a drag ends. The cover fills its width.
- The sidebar holds the now-playing panel, with the queue below it filling the rest of its height.
- **Notices** are desktop notifications, sent through the freedesktop notification service, whether the window is shown or hidden. They have levels: information, such as tracks being added to a playlist, warnings, such as a track being skipped, and errors (see milestone 13). Until milestone 13, they were a small popup at the bottom right of the window, shown until dismissed.

### Now-playing panel

- **Queue collapsed:** a large cover of the current track's album, the track's details, then volume, previous, play or pause, next and stop buttons, and a seek bar that seeks when released. The volume button's icon reflects the volume, and it shows or hides a volume slider between the buttons and the seek bar.
- When nothing is current, the track's details keep their album and artist line, empty, so that the spacing stays the same.
- **Queue expanded:** the queue grows upward, and the panel becomes a single row with a small cover, the track's details and the previous, play or pause and next buttons. Stop, volume and the seek bar are hidden.
- The user expands or collapses the queue with a manual toggle, on the right of the queue's header, after Clear. Changing page doesn't expand it, but resizing the window can (see [Window resizing](#window-resizing)).
- The user's choice is saved in `state.sqlite`.

### Queue

- Two columns: each `Enqueue` item on the left, beside every `Play` item that it yielded on the right. The whole queue is shown, not only a selected entry.
- Played entries and tracks are dimmed, and the current entry and track are highlighted. The queue doesn't scroll by itself.
- Selecting a track jumps to it. An entry can be removed or decomposed, and the queue can be cleared. An entry's right-click menu can also remove it.
- Since 2026-12-22, each of an entry's tracks has a remove button, shown while it's hovered, or always on devices that can't hover, before its duration, as a playlist's rows have. Since 2026-12-28, the hovered one is over the duration, as a single track's actions are, rather than after it, so that durations line up. It removes the track from the entry, and its right-click menu can too. While a Set is open in place of the queue, it removes the track from the Set instead, as its menu already did. Each track's row is no longer a button, so that it can hold one, but looks like one.
- Entries are reordered by dragging an item onto another entry, which it takes the place of.
- Artists, albums, tracks and playlists can be dropped on the queue from elsewhere (see [Dragging to the queue](#dragging-to-the-queue)).

### Content area

- Tabs across the top switch between top-level pages. More can be added later, so adding one should be easy.
  1. **Artists**: a grid of album artists, sorted as chosen (see [Sorting the grids](#sorting-the-grids)).
  2. **Albums**: a grid of albums, like the artists' grid, sorted as chosen.
  3. **Playlists**: Lists and Sets together (see [Playlists tab](#playlists-tab)).
  4. **History**.
- The last open tab is saved in `state.sqlite` and reopened at the next launch. Otherwise, it opens on Artists.
- Wherever a list of tracks is shown, its number of tracks and total duration are shown with it. That includes album pages and their tracklists, playlist pages and an artist's songs page, but not the queue or the History tab.

### Sorting the grids

- While the Artists or Albums grid, or an artist's page, is open, menus at the right of the tabs choose how it is sorted: a primary sort, and a secondary one to break ties. Each has a button that reverses it.
- Artists: Name, First Album Release, Number of Albums, Number of Tracks and Recently Played. By default, Name then First Album Release.
- Albums: Artist Name, Album Name, Release Date, Number of Tracks and Recently Played. By default, Artist Name then Release Date, which is library order.
- An artist's albums, on their page: the same as Albums, except Artist Name. One choice is used for every artist, and for their songs page. By default, Release Date then Album Name.
- Choosing a key starts it in its usual direction: names and dates ascending, and counts and recent plays descending.
- Missing values, such as no date or never having been played, come last in either direction. Rows that still tie are in library order.
- Numbers of tracks count default tracklists, as `album.track_count` does.
- Choices are saved in `state.sqlite`, and read before the window opens.
- Sorting is done in SQL. Each key is a fixed expression, so nothing the user enters reaches the query. Recently Played reads the history, which is attached read-only to the interface's library connection.

### History tab

- Every play, newest first, grouped under a heading for each day, in local time. More are read as the list is scrolled to its end.
- Each row has the time, a small cover, the title and track artist, and the album artist and album, which open their pages. The track artist follows the title, only where it differs from the album artist, as on album pages (2026-12-16). Selecting a row adds its track alone to the end of the queue.
- New plays appear at the top as they are recorded. The player's state counts them, so the tab reads only those after the newest it has.
- The number of plays hidden, because their tracks aren't in the library, is shown at the top.
- The interface reads the history through its own connection, while the player core writes through another.

### Playlists tab

- Lists and Sets together, each labelled with its type, with a filter to show only Lists or only Sets. Ordered by name **(proposed)**.
- (changed 2026-12-22) The filter isn't saved. It shows every playlist whenever the tab is opened.
- Since 2026-12-22, the filter is saved for each library, as `playlists.filter` in its settings, like the grids' sorts, and kept whenever the tab is opened again, including after restarting. The search isn't saved, and is still cleared as before.
- Lists and Sets can be created, renamed and deleted. Each opens its own page.
- A New button beside the filter opens a popup for the name and whether it is a List or a Set. The new playlist is empty, and its page opens.
- Since 2026-12-22, New is icon-only, with Add to Playlist's `playlist-symbolic` icon and the tooltip "New: create a playlist or query", styled like the sort direction buttons rather than as a bordered button. It no longer stretches when the filter has its own row.
- Since 2026-12-22, while the filter shows only Lists, Sets or queries, New starts with that kind chosen. With every playlist shown, it starts with List, as before.
- Rename and Delete buttons are on a playlist's page. Rename opens a popup with the name filled in, and Delete asks for confirmation.
- A name that is already taken is refused in the popup.
- Selecting the image on a playlist's page picks a new one with the system's file picker, and a button removes it.
- A playlist's page is laid out like an album page, with its image, name and type, Enqueue and Shuffle, and a Back button.
- A List's tracks are shown in order, with columns for a small cover, the title, album artist and album, as in the History tab. A track's own artist follows its title if it differs from the album artist.
- A Set's tracks are grouped by album artist, beside their image and name, and then by album, beside its cover and title, in columns like the queue's. The images are at least 120 px square, and grow with the window up to 180 px. Since 2026-12-13, an album artist's heading is instead their stylised name, or their name without one, above their albums, leaving the albums the whole width.
- Missing entries are hidden, and how many is shown at the top, as in the History tab. Queueing a playlist with missing entries notifies the user, as restoring the queue does.
- A List's entries can be reordered and removed, and a Set's removed. Missing entries are kept in the file where they were, as far as possible.
- A List's tracks are reordered by dragging one onto another, which it takes the place of. While dragging, the row shows where it will go, as in the queue.
- A track is removed by a button that appears while it is hovered, or from its right-click menu, which has "Remove from playlist" on its playlist's page. Only that entry is removed, even if the List repeats the track. A Set's artists and albums can be removed in the same ways, from their headings. Nothing asks for confirmation.
- A "Remove missing tracks" button, beside the count of missing entries, removes them from the file.

### Queries in the Playlists tab

- Queries are listed in the Playlists tab with Lists and Sets, labelled "Query", and the filter gains a Queries option. They share most of what a playlist has: a tile, a page with Enqueue and Shuffle, a right-click menu, and renaming and deleting.
- Unlike a playlist, a query's results can't be added to, removed from or reordered. It isn't offered in "Add to playlist", and can't be opened in the sidebar.
- A query's name is its file's name, without `.sql`, with the same replaced characters as a playlist's. Its name can't be the same as a playlist's, ignoring case.
- A query may have an image, like a playlist's, kept next to its file.
- New offers Query as a third kind. A new query starts with a short example, such as every track in library order.
- A query's page runs it when opened, and shows its results, laid out by their type: tracks as a List's are, and albums and artists as grids. Errors, such as invalid SQL or a missing identifier, are shown in place of the results.
- The page has a basic editor for the SQL: a monospaced text area, with Save and Revert buttons. Saving runs the query again.
- An "Open in editor" button opens the file in the system's default application for it. The page reads the file again when the window regains focus, or with a Reload button.

### Adding to playlists

- Right-clicking an item or track opens a menu with Enqueue, Shuffle and "Add to playlist". Enqueue and Shuffle add it to the end of the queue, as the pages' buttons do. Shuffle isn't offered for a single track. Escape or pressing outside it closes it.
- The menu is on tracks (on album, List and Set pages, in the History tab and in the queue), albums (in the Albums grid, on artist pages and as Set headings), artists (in the Artists grid and as Set headings), queue entries, tracklists' tabs and playlists. An artist's, album's or playlist's own page opens its menu too, from anywhere on the page that isn't another item.
- A playlist's menu also has Delete, which asks for confirmation as the page's button does.
- Albums and artists add the tracks that queueing them would. A queue entry adds the tracks it holds, in their order. A List has them appended, including repeats, and a Set merges them in.
- Tracks that aren't in the library, such as a playlist's missing entries, aren't added.
- The queue's header has a Save button, before Clear, which saves every track in the queue, including played ones, to a playlist.
- Either opens a popup listing Lists and Sets together, with their images and types, and an option to create a new one, which the tracks are then added to. A notice says how many were added.
- The webview's own menu is disabled everywhere. Ctrl+Shift+I opens its developer tools, in release builds too.

### Dragging to the queue

- Every artist, album, track and playlist in a list or grid can be dragged: in the Artists, Albums and Playlists tabs, on artist, album and playlist pages, including a Set's headings, in the History tab and on an artist's songs page.
- Dropping one on the queue adds it where it was dropped, as Enqueue would add it to the end. Dropped onto an entry, it goes after that entry, onto the queue's header, it goes at the start, and below the last entry, it goes at the end.
- While dragging over the queue, it shows where the item will go, with a line as reordering does.
- While a playlist is open in place of the queue, dropping adds to the playlist, as "Add to" does. A Set merges the tracks in, wherever they were dropped.

### Editing in place of the queue

- A playlist can be opened in the sidebar in place of the queue, so that it can be quickly built and edited. "Edit in sidebar" opens it, from a button on its page, beside Rename and Delete, and from its right-click menu.
- The queue's header then shows the playlist's name followed by "(List)" or "(Set)", and Clear becomes Close. Save is hidden.
- Opening a playlist puts the queue aside, with its position, and the playlist becomes the queue, paused at its first track. It is played like the queue, and selecting a track jumps to it.
- Closing it brings the queue back, paused where it was. Nothing about playing the playlist is kept. Opening another playlist closes the first, without bringing the queue back in between.
- While a playlist is open, the saved queue is the one that was put aside, so a restart brings back the queue, not the playlist.
- The sidebar uses the queue's styles. A List's tracks are each an entry, which can be dragged to reorder it. A Set's tracks are grouped into an entry for each album, like a queued album, and can't be dragged.
- Each change is written to the playlist's file, and the sidebar is rebuilt from it, so a Set stays in library order. The current track keeps playing if it is still in the playlist.
- Entries and tracks are removed from the playlist by the queue's buttons and menus. Decompose isn't offered.
- While a playlist is open, Enqueue becomes "Add to" the playlist's name, wherever it is, and selecting what would usually be queued, such as a track on an album's page, adds it to the playlist instead. Shuffle becomes "Shuffle into" the playlist, which adds the tracks in a shuffled order, and is hidden for a Set.

### Artist page

- Opens when an artist is selected, such as from the Artists grid.
- Follows `./music/new.html`: a large background image across the top, fading at the bottom into a fixed theme colour, not one from the image. No biographies.
- The stylised name sits over the image at the bottom left, falling back to the artist's name as text.
- On a wide window, such as 2560 × 1080, the background would push the stylised name off the screen. How far it is pushed down is limited, so that the stylised name and a row of albums can always be seen without scrolling.
- Selecting the stylised name opens the artist's songs page: every track the artist would queue, grouped by album, beside its cover and title, as on a Set's page. Albums are sorted by the same choice as the artist page's, with Enqueue, Shuffle and a Back button as on the artist page.
- Enqueue and Shuffle buttons sit over the image at the bottom right. They add the artist, or the artist shuffled, to the end of the queue, without changing what is playing.
- The artist's albums are a grid below, on the solid colour, with their years, sorted as chosen. Selecting one opens its album page.
- A Back button at the top left returns to the previous view. It follows the full navigation history, which opening a tab clears.
- Back returns to where the previous view was scrolled, once it has read enough to reach there. The History tab keeps reading older plays until it does (2026-12-16).

### Album page

- Opens when an album is selected, from the Albums grid or an artist page.
- The background is the album's own `bg.jpg` or `bg.png`, if it has one, else the album artist's image, fading into the same theme colour as the artist page. It fades sooner than on the artist page, so that the tracks over it are easy to read.
- The album's cover is shown large, over the background. Beside it are the title, the album artist, which opens their page, and the date. Enqueue and Shuffle buttons, which work as on the artist page, are at the bottom right, in the same place as the artist page's.
- A list of the tracks in the album's default tracklist, each with its track number, so tracks that it leaves out are hidden. Without a default, every track is listed. Selecting a track adds it alone to the end of the queue.
- An album with alternate tracklists has a row of tabs below the album's details, above the tracks: the default first, selected whenever the page opens, then one for each alternate. The tabs replace the "Other tracklists:" list and the tracklists' sub-pages.
- The default's tab is labelled "Album". If the default has the same tracks, in the same order, as another tracklist in the album's directory, its tab takes that tracklist's name instead, and the other tracklist's tab is hidden. If several match, the first by name is used. This is usually because the default is a symlink to the other, but the app doesn't know that.
- The scanner finds the match. The duplicate stays in `library.sqlite`, so queries and saved queue entries that use it still work.
- If hiding the duplicate leaves no alternates, the album has no tabs.
- Selecting a tab shows that tracklist's tracks, and Enqueue and Shuffle then queue it. Changing tab isn't added to the navigation history, so Back leaves the album.
- An album without alternates has no tabs.
- A Back button at the top left, as on the artist page.

### Window resizing

The layout drops regions as the window gets smaller:

| Window size | What's shown |
| --- | --- |
| Wide and tall enough | Everything |
| Too narrow | The sidebar only: now playing and the queue |
| Too narrow and too short | The full now-playing panel only, with the cover the largest square that fits |
| Wide enough but too short | Everything, with the queue expanded |

- Too narrow is when the content area would be under 340 px. With the sidebar at 360 px, that is below 700 px, so half of a 1920 px screen has the full layout.
- Too short is when the full panel, whose cover is as tall as the panel is wide, and a few of the queue's rows don't fit: below the panel's width plus 290 px. With the sidebar at 360 px, that is below 650 px. Without the content area, the panel is as wide as the window, so a narrow window needs to be taller.
- The window can't be smaller than 360 px square, the sidebar's narrowest width.
- Without the content area, the sidebar fills the window, and so does the cover. With only the now-playing panel, the cover instead grows or shrinks to fit the space that the rest of the panel leaves.
- Expanding the queue because the window is too short lasts until it is resized again, and doesn't change the saved choice. Meanwhile, the queue's toggle is hidden. Once the window is tall enough, the saved choice applies, so a queue that the user expanded stays expanded.
- Hidden regions keep their state, such as the pages that led to the current one.
- The sort menus move below the tabs when they don't fit beside them. Since 2026-12-12, below a tab bar width somewhat over what the tabs and the widest sort menus or playlist filters need together, the sort menus always have their own row, and the tabs and the menus stretch to fill their rows. Flexbox can't tell when items have wrapped, so this is a fixed width, rather than wherever they would wrap.
- On a narrow page, a page header's details are below its image, rather than beside it (2026-12-12).

### Open questions

- In the narrow layout, can the content area be reached other than by widening the window?

## Architecture

- **UI**: sends commands and displays state.
- **Player core**: its own thread. Owns the queue and history, and drives audio. Items are resolved before they are sent to it, so it doesn't use the library.
  - It runs for the whole app, and is told to open and close libraries. Opening one gives it the library's root, history and `state.sqlite`, and closing it saves the queue, stops playback and empties the queue. The volume is shared, so it stays.
  - The player's state has the open library's root, so that the media controls and the tray find covers in whichever library is open, and show nothing playing without one.
- **Interface**: what is shared between libraries, such as the settings, notices and window, is kept for the whole app. Everything that belongs to a library, such as its connections, artwork handlers, pages and navigation, is rebuilt whenever one is opened. Opening a library always closes the interface's view of the last one first, so that their artwork handlers, which share names, don't clash.
- **Audio**: its own thread behind a thin layer, the `Output` trait, so the crate can be replaced and the core can be tested without it.
- **Library**: scanner, SQLite and ordering.

### Runtime

- Dioxus desktop provides a multi-thread Tokio runtime, so the app does not create its own. If one is ever started first, it must be multi-thread.
- `tokio` is a direct dependency for channels only, such as `watch` for player state. The player core uses them from its own thread, so it can run and be tested without the GUI.
- Diesel and scanning are synchronous. They run on ordinary threads or with `spawn_blocking`, never directly in a UI task.
- A Dioxus task awaits state changes from the player core and updates signals.
- Media keys are async, through MPRIS on D-Bus.

## Technology

| Purpose | Candidate | Status |
| --- | --- | --- |
| GUI | Dioxus desktop 0.7 (webview) | Confirmed, with images outside the bundle. On desktop, its `DataTransfer` setters do nothing, but WebKitGTK only drops drags that carry data, so `gui/drag.js` gives each drag some |
| Audio | rodio 0.23, decoding with Symphonia | Confirmed. Gapless, with exact seeking. FLAC output is sample-exact |
| Database | Diesel 2.4 (SQLite) | Confirmed. 2.4 is required for the authorizer |
| Tags | `lofty` 0.25 | Confirmed. Reads every file. FLAC values match `metaflac`, but MP3 values were only looked over |
| Media keys | `mpris-server` 0.11, with its `tokio` feature | Confirmed with real keys. Use `Server`, as `Player` is not `Send` |
| Async runtime | Tokio, through Dioxus | Enabled by default in Dioxus desktop 0.7.10 |
| Notifications | `notify-rust` 4.19, with zbus on Tokio | Confirmed |

The native Dioxus renderer is not proposed because Blitz, which it uses, is pre-alpha.

## Reuse from the prototype

The prototype was removed in milestone 2, along with the `metaflac` submodule and its migration. It can be read at commit `3a4d571`.

Reused, with changes:

- **`ArcStr`, `PathBuf`, `Duration` and `OptionU16` newtypes**: the conversions to and from SQL. The existing `unsafe` code is fine to keep. `OptionU16` overrides `from_nullable_sql`, as otherwise Diesel rejects nulls before it sees them.
- **`Date`**: a year with an optional rest, ordered by its fields, and parsed with `ct-regex`. `YYYY-MM` and conversion to SQL were added. `ct-regex` was later removed (2026-12-07), with dates parsed by splitting on dashes.
- **`slice_as_one` and `into_boxed_error`**: `slice_as_one` only for tags with a single value.
- **Sort name falling back to name**, and original date falling back to date.
- **Artwork fallbacks**, as described under [Artwork](#artwork).
- **Setup**: `diesel.toml`, Diesel migrations, and enabling foreign keys for each connection.

Not reused:

- **`metaflac`**, including the local copy, and `FromFlacMeta`. `lofty` replaces both, and also reads MP3s.
- **`calculate_duration`**: it multiplies by the sample rate instead of dividing. `lofty` provides the duration.
- **The schema and models**: they have MusicBrainz IDs, separate `album_artist` and `artist` tables, and name-based keys.
- **The `Ord` implementations**: they sort artists by name and a track's albums by title, unlike [Order](#order).
- **`Library`, `Queue`, `History` and the traits in `model/mod.rs`**: these are only placeholders.

## Milestones

1. **Spikes** (done 2026-12-01, on the `spikes` branch): gapless FLAC, local artwork in Dioxus, media keys, tags, Diesel read-only and attached databases. *Done when each crate is confirmed or replaced.* All were confirmed.
2. **Library** (done 2026-12-01): scanner, schema, tracklists, ordering. *Done when every album and tracklist loads, with outliers reported.* All load, with no problems found in the collection. `history.sqlite` was left for milestone 3.
3. **Player core** (done 2026-12-01): queue with lazy audio loading, seek, previous, decompose, `Shuffled`, history, saved queue. *Done when it runs headless, with queue tests.* Media keys were brought forward from milestone 4, and volume control was added.
4. **GUI, first daily version** (done 2026-12-03): artist and album pages, two-list queue, history, transport controls, including volume, alternate tracklists, artist ordering and shuffle. Queueing an album or artist already plays in the expected order, so "artist ordering" became sorting the Artists and Albums grids. Saving the volume, the volume button and moving the queue's toggle were added along the way, and window resizing was kept rather than moved to a later milestone. Done in steps, checking in after each:
   1. The window, replacing the headless loop: the sidebar, with a collapsible now-playing panel holding the controls, the content area and notices. (done 2026-12-03)
   2. The artwork asset handler, with the cover in the now-playing panel. (done 2026-12-03)
   3. Tabs, with the Artists and Albums grids, and a placeholder for Playlists. (done 2026-12-03)
   4. Artist pages, with Play and Shuffle, and album pages, with alternate tracklists as sub-pages. Back buttons. (done 2026-12-03)
   5. The two-list queue. (done 2026-12-03)
   6. The History tab. (done 2026-12-03)
   7. Sorting the Artists and Albums grids, and an artist's albums, with the choices saved in `state.sqlite`. (done 2026-12-03)
   8. Saving the volume in `state.sqlite`, with the playback position. `--volume` replaces it for a launch. (done 2026-12-03)
   9. The volume button, left of the controls, which shows or hides the slider and whose icon reflects the volume. (done 2026-12-03)
   10. Moving the panel's toggle into the queue's header, after Clear, and naming it after the queue's state. (done 2026-12-03)
   11. Saving whether the queue is expanded, and the last tab, in `state.sqlite`. (done 2026-12-03)
   12. Window resizing, with breakpoints of 700 px wide and 650 px tall. The sort menus drop their labels when the tab bar is narrower than 840 px, and wrap below the tabs when they still don't fit. (done 2026-12-03)
   13. Resizing the sidebar by dragging its edge, with the cover filling its width and the breakpoints scaling with it. Its width is saved in `state.sqlite`. (done 2026-12-03)
5. **Playlists and sets** (done 2026-12-05): Lists and Sets, created and edited in the interface. Play was renamed Enqueue along the way, and a right-click menu replaced the webview's own, with Ctrl+Shift+I kept for the developer tools. Done in steps, checking in after each:
   1. Reading and writing Lists and Sets, with their path types and `Enqueue` items that hold their tracks once read, and saving them with the queue. Tests. (done 2026-12-05)
   2. The Playlists tab, with its filter, and a page for each playlist, with Play and Shuffle. Missing entries are hidden and counted. (done 2026-12-05)
   3. Creating, renaming and deleting playlists, and their images. (done 2026-12-05)
   4. The right-click menu and the popup for adding to a playlist, on each page and in the queue, and saving the whole queue. (done 2026-12-05)
   5. Reordering and removing entries on a playlist's page. (done 2026-12-05)
   6. Opening a playlist in place of the queue. Done in smaller steps: (done 2026-12-05)
      1. The player core: putting the queue aside and bringing it back, replacing the queue without interrupting the current track, and saving the queue that was put aside. Tests. (done 2026-12-05)
      2. The sidebar: showing an open playlist, with its header and Close, editing it there, and Edit in sidebar. (done 2026-12-05)
      3. Elsewhere: Enqueue and Shuffle adding to the open playlist, and selections that usually queue adding to it. (done 2026-12-05)
6. **Interface improvements** (done 2026-12-05). Done in steps, checking in after each:
   1. The now-playing panel keeping its album and artist line, empty, when nothing is current. (done 2026-12-05)
   2. The first track added becoming current when nothing is. Tests. (done 2026-12-05)
   3. Numbers of tracks and durations wherever a list of tracks is shown. (done 2026-12-05)
   4. Tracklists as tabs on the album page, instead of sub-pages, without adding to the navigation history. (done 2026-12-05)
   5. An artist's songs page, opened from the stylised name on their page. (done 2026-12-05)
   6. Limiting how far the stylised name is pushed down on wide windows, so a row of albums is always visible. The background carries on behind the albums, and backgrounds end at the bottom of the page, so they never make it scroll. (done 2026-12-05)
   7. Dragging artists, albums, tracks and playlists onto the queue, where they are added. Dropped onto an entry, they go after it, and onto the queue's header, at the start. (done 2026-12-05)
   8. Fixing the alignment of the album artists' and albums' names on a List's page, by giving durations a fixed width. (done 2026-12-05)
7. **SQL queries** (done 2026-12-06). Done in steps, checking in after each:
   1. Running queries: the read-only connection with the history attached and the authorizer, rows converted to items by their type, and a Query `Enqueue` item that is held and saved with the queue. Tests.
   2. Queries in the Playlists tab, with the filter's Queries option, and a page for each, showing its results or its error, with Enqueue, Shuffle and the right-click menu. (done 2026-12-05)
   3. Creating, renaming and deleting queries, and their images. (done 2026-12-05)
   4. The editor on a query's page, and opening the file in the default editor, from the page and the right-click menu. (done 2026-12-06)
8. **Suspend to background** (done 2026-12-06): provide a tray icon and continue playback when main window is closed. Closing the window hides it, keeping the webview, and the tray uses `ksni`, since Dioxus's `tray-icon` gets no clicks on Linux. Done in steps, checking in after each:
   1. Closing the window hiding it, and the tray icon, with a placeholder image, left-clicking it toggling the window, and a menu with Show or Hide, and Quit. MPRIS's Quit and the menu's exit the app. Animation frames are replaced by timers while the window is hidden, because Dioxus runs no tasks until its edits are applied on a frame. (done 2026-12-06)
   2. Saving the window's size, position and whether it's maximised, in `state.sqlite`, when it is hidden and as the app exits, and restoring them when it is shown and at startup. The size and position from before maximising are kept. A position off every screen is left to the window manager when showing, and centred on the primary screen at startup, since it can only be checked once the window exists. (done 2026-12-06)
   3. Play or Pause, Next and Previous in the menu, and the current track's title and artist as the tooltip. Showing the track in the menu was tried and dropped. (done 2026-12-06)
   4. The current album's cover as the icon, with the placeholder when nothing is current or the album has no cover. (done 2026-12-06)
   5. MPRIS's Raise showing and focusing the window. The tray's and MPRIS's requests share one channel, so MPRIS's work without the tray. (done 2026-12-06)
9. **Further modifiers** (discarded 2026-12-06): track and duration limits, and nesting in the GUI.
10. **Interface tweaks** (done 2026-12-07): consistent icons, icon-only actions and consistent casing. Done in steps, checking in after each:
    1. Icons from the system's theme: an asset handler serving symbolic icons, looked up through GTK's icon theme, and drawn as masks in the text colour. Without one in any theme, the current character is shown. Used first for the transport controls, the volume button and Shuffle, which also centres them in their buttons. (done 2026-12-06)
    2. The other icons: Back, the sort direction, the queue's toggle, Decompose, removing an entry, closing a notice and the artwork placeholder. (done 2026-12-06)
    3. Icon-only actions, with the name and any description as the tooltip, such as "Save: save the SQL, then run it": Enqueue and Shuffle, Edit in Sidebar, Rename and Delete, the query editor's buttons, and the queue's header. "Remove missing tracks" and the popups' buttons stay as text. Page actions are styled like the Back button. (done 2026-12-06)
    4. Casing: title case for every action, and sentence case for every notice, by capitalising notices as they are shown. Popup errors and errors on pages are capitalised too, and icon buttons' tooltips and popups' titles name their actions in title case. (done 2026-12-06)
    5. Letting the stylised name be up to 300 px tall and 700 px wide, after the transparent borders were trimmed from the collection's images, with the hero tall enough for it. (done 2026-12-06)
    6. Moving pages' actions just to the right of the image, below the page's details, in one row with Enqueue and Shuffle first. On artist pages, they are just to the right of the stylised name. (done 2026-12-06)
    7. A settings button, replacing the volume button, which shows or hides a settings row in place of the volume slider. The volume icon, which reflects the volume, moves into that row as the slider's label. Stop and the settings button swap places, so Stop is left of the controls and the settings button right. (done 2026-12-06)
    8. Toggling between the cover in the album's directory and the one embedded in the track, which may differ, with a button in the settings row. It's one setting for the whole app, saved in `state.sqlite`, and is used for everything about the current track: the now-playing cover, the tray icon and MPRIS's artwork. Album pages and grids keep the directory's cover. Without the chosen cover, the other is used, then the placeholder. Moved here from [Future, low priority](#future-low-priority). For MPRIS, an embedded cover is written to a `covers` directory in the data directory, which only keeps the latest. (done 2026-12-06)
    9. Tracklists: the default's tab is labelled "Album", and a default matching another tracklist takes that tracklist's name, with the duplicate's tab hidden (see [Album page](#album-page)). The scanner stores the match in `tracklist.same_as`. (done 2026-12-07)

    Icons (approved 2026-12-06), by their freedesktop names, each with `-symbolic`: `media-skip-backward`, `media-playback-start`, `media-playback-pause`, `media-skip-forward`, `media-playback-stop`, `audio-volume-muted`, `-low`, `-medium` and `-high`, `media-playlist-shuffle`, `list-add` (Enqueue), `sidebar-show` (Edit in Sidebar), `document-edit` (Rename), `edit-delete`, `document-save`, `document-revert`, `text-editor` (Open in Editor), `view-refresh` (Reload), `window-close` (Close, closing a notice and removing a playlist's or query's image), `edit-clear-all` (Clear), `pan-up` and `pan-down` (the queue's toggle), `go-previous` (Back), `view-sort-ascending` and `-descending`, `view-list` (Decompose), `list-remove` (removing an entry) and `audio-x-generic` (the artwork placeholder). The queue's Save uses `document-save`, like the query editor's. Also `open-menu` (settings) and `image-x-generic` (the cover toggle), for steps 7 and 8.

11. **Library management** (done 2026-12-07): a library selection screen, reopening the last library, closing a library, library names, a manual rescan, and splitting what is shared between libraries from what belongs to one. Done in steps, checking in after each:
    1. The shared data directory, `$XDG_DATA_HOME/music-player`, with `app.sqlite` holding the settings and volume, which move out of `state.sqlite`, and `covers`. Tests. (done 2026-12-07)
    2. Each library's files in its `.music-player` directory, and the scanner skipping directories starting with `.`. The list of known libraries and the last one open, in `app.sqlite`, reopened at startup, with `--library`. Tests. (done 2026-12-07)
    3. Opening and closing libraries while the app runs: the session built from a library, and the player, MPRIS and tray going without one. Tested only, as nothing in the interface opens or closes a library until step 4. (done 2026-12-07)
    4. The library selection screen, with Add, Open, Remove and Delete, and Close Library. Each database connection also waits for another's write, rather than failing as locked, now that several write to `app.sqlite`. (done 2026-12-07)
    5. Library names: saving them in `app.sqlite`, renaming them on the selection screen, and showing the open library's in the window's title. The last tab and the grids' sorts were also made to belong to each library. (done 2026-12-07)
    6. Rescan, with the scan's problems shown in the interface. (done 2026-12-07)
12. **Thumbnails** (done 2026-12-09): images resized in Rust with a high-quality filter, rather than scaled down by the webview. The webview's scaling samples too few pixels, so covers with thin lines, such as AM, Tranquility Base Hotel + Casino, Greatest Hits and In Utero, break up at 240 px and worse at 40 px. Each image is resized with `image`, using `Lanczos3` or `CatmullRom`, to the size it's shown at times the device pixel ratio, and served by the asset handlers in place of the original. Decided 2026-12-09:
    - Album covers and artists' mugs, icons and stylised names are thumbnailed. Backgrounds, embedded covers and playlists' and queries' images are served as they are.
    - There are four sizes, 64, 192, 384 and 768 px, along the image's longer side. An image asks for the size it's shown at, times the device pixel ratio, rounded up to the next of them. Anything larger gets the original.
    - An original no larger than the size asked for is served as it is, never upscaled.
    - Thumbnails are made when first requested, on a blocking thread, and cached in a `thumbnails` directory in the library's `.music-player` directory. A thumbnail older than its original is made again.
    - The original is shown straight away, and the thumbnail is loaded beside it and replaces it once loaded. (changed 2026-12-20: only for images sized by the image itself, as in milestone 19's "Thumbnails first")
    - The app removes thumbnails that are no longer needed.
    - Stale thumbnails are removed during each scan: those whose original is missing, has been modified since, or is no larger than the thumbnail's size.
    - Images are resized with `Lanczos3` and keep their original's format, so PNGs keep their transparency. JPEGs are saved at quality 90. Each is at `thumbnails/<size>/<path>`, where `<path>` is the original's path relative to the library.
    - An image measures itself in the webview, and the size is a query parameter in its URL, such as `?size=192`.

    Steps (approved 2026-12-09), checking in after each:
    1. Making and caching thumbnails, and serving them from the artwork handler when a size is asked for. Tests. Thumbnails are also turned by their original's EXIF orientation, as they don't keep it. (done 2026-12-09)
    2. Images asking for their size, showing the original until the thumbnail has loaded. (done 2026-12-09)
    3. Removing stale thumbnails during scans. Tests. (done 2026-12-09)
13. **Desktop notifications** (done 2026-12-09): notices sent as desktop notifications, through the freedesktop notification service on D-Bus, replacing the popup in the window. Decided 2026-12-09:
    - Every notice becomes a notification, whether the window is shown or hidden. The popup, its Dismiss and Dismiss All buttons, and its styles are removed.
    - Notifications are sent with `notify-rust`, which uses zbus 5, as `ksni` does.
    - Urgency follows the level: information is low, warnings normal and errors critical. Timeouts are left to the notification server, which usually keeps critical notifications until they are dismissed.
    - Notices stay in sentence case. If a notification can't be sent, its text is printed instead.
    - A scan's problems are grouped, rather than sent one each:
      - One notification for each album with problems, summarised as "Scan: Artist/Album, 3 problems". The body lists every problem, without the album's path in front. Long lists are left for the server to cut off.
      - Problems that belong to an artist rather than one album, such as its tracks disagreeing on the artist's name, get one notification for each artist, in the same form.
      - Anything left, such as misplaced or unreadable files and two directories holding the same album, goes in one "Scan: other problems" notification.
      - Every problem is still printed, as now.

    Steps, checking in after each:
    1. Sending notices as desktop notifications, with urgency by level, and removing the popup. Scan problems are still sent one each. (done 2026-12-09)
    2. Grouping a scan's problems by album, then artist, then the rest. Tests. (done 2026-12-09)
14. **Formats** (done 2026-12-12): PNG artwork in place of JPEG, and WAV tracks. Decided 2026-12-10:
    - `cover.jpg`, `mug.jpg` and `bg.jpg` may each be a `.png` of the same name instead. If both are present, the `.jpg` is used, silently. `text.png` and `icon.png` don't accept a `.jpg`.
    - WAVs are scanned and played like FLACs and MP3s. Their tags are read only from the ID3v2 chunk, as a generic `Tag`, like an MP3's. A WAV without one is skipped, with a "no tags" problem.
    - Embedded covers in WAVs are read from the same chunk.

    Steps, checking in after each:
    1. PNG artwork for `cover`, `mug` and `bg`. Tests. (done 2026-12-10)
    2. WAV tracks: scanning, tags, playback and embedded covers. Tests. Tags over lofty's 16 MiB limit, usually from a large embedded image, are reported as too large. (done 2026-12-12)
15. **Android spikes** (done 2026-12-12, on the `android-spikes` branch): Dioxus on Android through the system WebView, playback through cpal's AAudio backend, reading a library through "all files access", and a foreground service with a MediaSession, reached through JNI. *Done when each is confirmed or replaced.* Whether a library can stay a plain directory, or needs Android's storage framework and its `content://` URIs instead of paths, is decided here, as the scanner, path identity and tag reading all assume paths. Approved 2026-12-12, on the `android-spikes` branch, as one app in `spikes/android/`, tested on a OnePlus 13 over USB, with the library at `/storage/emulated/0/Music/albums`. Done in steps, checking in after each:
    1. Toolchain: an `android` dev shell in the flake, with the SDK, NDK, JDK 17 and Rust's `aarch64-linux-android` target, and a minimal Dioxus app built with `dx` and shown on the phone. (done 2026-12-12)
    2. Playback: a FLAC played gaplessly through rodio and cpal's AAudio backend. Brain Damage into Eclipse was gapless, through a 44.1 kHz stereo AAudio stream. (done 2026-12-12)
    3. Storage: "all files access" requested, then the library read with `std::fs`, tags with lofty, and a SQLite database opened. The permission is requested from a custom `MainActivity.kt` rather than through JNI, which dx allows, along with a custom `AndroidManifest.xml`. SQLite works on shared storage in WAL mode, with an attached database. (done 2026-12-12)
    4. Background playback: a foreground service, in Kotlin, with a media notification and a MediaSession, playing on with the screen off, and lock screen and Bluetooth controls reaching Rust. The JNI functions may use `unsafe`, kept in one small module behind wrapper functions that handle it (approved 2026-12-12). Kotlin passes Rust the VM and its class at launch, so the only `unsafe` is `no_mangle` on the functions Kotlin calls. Playback went on in the background and with the screen off, and the notification's and lock screen's controls reached Rust. The service holds a partial wake lock, which the app should only hold while playing. (done 2026-12-12)

    All were confirmed. A library stays a plain directory, through "all files access", rather than Android's storage framework, which would need the scanner rewritten around `content://` URIs and the databases moved out of the library. Only sideloading is planned, so Google Play's limits on the permission don't matter (decided 2026-12-12).
16. **Platform separation** (done 2026-12-12): the Linux-only features behind traits, as audio already is behind `Output`, so that other platforms can provide their own. No change on Linux. Covers:
    - MPRIS, the `ksni` tray, desktop notifications through `notify-rust`, the GTK icon theme, `xdg-open` and `XDG_DATA_HOME`.
    - Linux-only dependencies, and cpal's `pipewire` and `realtime-dbus` features, enabled only on Linux. SQLite bundled where there's no system library.
    - Desktop-only code, such as window geometry, hiding to the tray and the developer tools shortcut, kept out of other builds.

    Approved 2026-12-12. Decided 2026-12-12:
    - Each platform's implementations are chosen at compile time, with `cfg` and type aliases, never `dyn`.
    - Other platforms get implementations that do nothing, until their own milestones. Icons fall back to the text characters that are shown when the theme lacks an icon.
    - The Android dev shell is on main, so that the Android build can be checked.

    Steps, checking in after each:
    1. A `platform` module, with a trait for each of media controls, the tray, notifications, icon lookup, opening files and the app's data directory, and the Linux code moved behind them, including `src/desktop/`. No change in behaviour. (done 2026-12-12)
    2. Linux-only dependencies and cpal's features only on Linux, SQLite bundled elsewhere, desktop-only code behind `cfg`, and the implementations that do nothing, so that the app builds for Android. A `build.rs` sets `cfg(desktop)` on everything but Android. Until milestone 17, the app builds for Android but stops at startup, without a data directory. (done 2026-12-12)
17. **Android support** (done 2026-12-12): the app running and playing on Android, with the interface as it is. Covers:
    - Asking for storage access, and choosing a library, as the webview's file pickers return URIs rather than paths. The same goes for playlist and query images.
    - Background playback through the foreground service, with a media notification. Media keys, the lock screen and Bluetooth controls go through the MediaSession, in place of MPRIS and the tray.
    - Saving the queue and position whenever the app is paused, as Android can stop it at any time without it exiting.
    - Notices as Android notifications.
    - Building with the NDK and `dx`.

    Approved 2026-12-12. Decided 2026-12-12:
    - The application ID is `com.inferno214221.musicplayer`.
    - A library is chosen with Android's folder picker, from Kotlin, and the folder it returns is converted to a path, such as `primary:Music/albums` to `/storage/emulated/0/Music/albums`. Only internal storage and SD cards convert. Images for playlists and queries come from Android's image picker, with their bytes copied.
    - The media notification shows the current track's cover, as do the lock screen and Bluetooth devices.
    - The interface changes only where it must for the app to work. The rest is for milestone 18.

    Steps, checking in after each:
    1. Running on the phone: `Dioxus.toml`, with a custom `AndroidManifest.xml` and `MainActivity.kt` in `android/`, the JNI bridge in `platform/android/`, and the app's data directory given by Kotlin. Done when the app opens on the phone, at the library selection screen, having asked for all files access. Android has no command line, so the arguments are only read on desktops, and C code is built for Android 8, the oldest with AAudio. (done 2026-12-12)
    2. Choosing a library and playing from it: the folder picker, converted to a path, and the image picker for playlists and queries. A `Pickers` trait gives the system's pickers, which only Android has, as desktops use the webview's. The image picker hasn't been tried on the phone yet. (done 2026-12-12)
    3. Background playback: the foreground service and MediaSession as `MediaControls`, with the track's details, cover and position, and play, pause, next, previous and seeking. The wake lock is only held while playing. Rust sends the cover's bytes, which Kotlin decodes, so Android doesn't use the cover cache. A library reopened with a current track shows the notification at once, paused. (done 2026-12-12)
    4. Saving the queue and position whenever the app is paused or stopped, and notices as Android notifications, asking for permission to send them. The queue was already saved on every change, so only the position is saved when Android suspends the app, through a `SaveProgress` command. Notices go to a channel for each level, and permission to post them is asked once all files access is given. (done 2026-12-12)
18. **Android interface** (done 2026-12-16): a redesign of the interface for touch and phone screens, starting from the narrow layout. Covers:
    - Long-press in place of the right-click menu.
    - Reordering the queue and Lists, and adding to the queue, without HTML dragging, which the WebView doesn't start from touch.
    - Actions that only appear on hover shown at all times, or moved into menus.
    - Whether the query editor and Open in Editor are kept, changed or left out.

    Approved 2026-12-12. Decided 2026-12-12:
    - (discarded 2026-12-12) The three panes become tabs, Playing, Queue and Library, switched between from a bar at the bottom. Playing is the now-playing panel, Queue the queue, and Library the content area, with its own tabs and pages. A playlist being edited takes the queue's place in the Queue tab, as it does in the sidebar.
    - Decided 2026-12-12, in place of tabs: the sidebar and the content area are two panes side by side, as on desktops, each filling the screen. Swiping left from the sidebar reveals the content area, and swiping right goes back, following the finger and snapping to whichever pane is more than half shown. Swiping up on the now-playing panel expands the queue, and swiping down collapses it, once the finger lifts, with a short animation. The queue's toggle is hidden on Android. The pane shown is remembered, and whether the queue is expanded uses the same setting as desktops. Swipes from the screen's edges are Android's Back gesture.
    - There is no right-click menu, and nothing in its place, such as long-press. Add to Playlist is the only action that the menu alone has, so it's added to page headers, after Shuffle, and to the queue's header, on desktops too, with the `playlist-symbolic` icon. Everything else the menu does is reachable from rows and page headers, once their actions are shown at all times. Artists and albums can only be queued from their pages.
    - The query editor is kept, but Open in Editor and Reload are left out, as Android has no editor to open a query in, and nothing else changes the file.
    - The queue, and Lists open in place of it, are reordered by dragging rows by a handle, with touch events, so that dragging doesn't get in the way of scrolling. Nothing is dragged from the library to the queue.

    Steps, checking in after each:
    1. Panes: swiping between the sidebar and the content area, and swiping the now-playing panel to expand and collapse the queue. Done once as tabs, then changed to swiping. The panes are a horizontal scroll container with CSS scroll snapping, one pane per swipe, and the pane shown is saved when a scroll ends. Swiping up or down also works on the queue's header and on the space after its entries, which stretches to the bottom, but not on its rows. The Papirus-Dark icons that the app uses are bundled on Android, from nixpkgs' `papirus-icon-theme`, through `PAPIRUS_SYMBOLIC` in the Android shell, and the app has a dark theme, so that Android doesn't darken it again. (done 2026-12-12)
    2. Actions without a menu or hovering: actions shown at all times, Add to Playlist in page headers and the queue's header, and Open in Editor and Reload left out. Actions shown only while hovered are always shown on devices that can't hover, rather than only on Android, and those of queue entries and a playlist's rows sit in their rows: before a track's duration, so that durations line up, and at the right of an item's title. The queue's Save button became Add to Playlist, on desktops too, and removing uses `window-close-symbolic`. A long press would open the menu, so it does nothing on Android. (done 2026-12-12)
    3. Reordering by touch: a handle on each row of the queue and of a List open in its place. Handles weren't needed, as the WebView already drags by touch. Instead, the queue's header became a drop target for entries, on desktops too, moving them to the start. (done 2026-12-12)
    4. Back button: Android's Back goes back through the content area's pages, in place of the app's own Back button, which isn't shown on Android. Where there's nothing to go back to, it does nothing, rather than closing the app. Decided 2026-12-12: an open popup, such as Rename, Delete or Add to Playlist, is closed first. On the sidebar's pane, Back collapses the queue if it's expanded, and otherwise does nothing. It doesn't close a playlist open in place of the queue. Kotlin hands every Back to Rust through an `OnBackPressedCallback`, and whatever handles it registers on a stack while it exists: the library view at the bottom, and each popup above it, through the shared `Popup` component. (done 2026-12-12)
    5. Tabs and grids: the content area's tabs are at the bottom of the screen, within reach, with the sort menus or playlist filters on their own row above them, and both rows are taller, to be easier to tap. The grids' tiles are narrower, with less space around them, so that three fit across a phone held upright. (done 2026-12-12)
    6. Page headers: on album, artist songs, List, Set and query pages, what is to the right of the image wraps below it, so that it fits on a phone. It's below the image whenever the page is narrow, on desktops too, through a container query on the page's width, rather than the window's, which the sidebar shares. (done 2026-12-12)
    7. Portrait only: the app doesn't rotate on Android, through the activity's `screenOrientation`. Android 16 ignores it on large screens, such as tablets. (done 2026-12-12)
    8. Track lists: on phones, the tracks of album, List and query pages have less padding at their sides. Each list of tracks is one grid, on desktops too, whose rows share its columns through subgrid, so that the number's and duration's columns fit the widest in the list, rather than a fixed width. A Set's albums are each their own list. Query rows have no column for a remove button, as they have none, and rows that aren't buttons are sized by their border box, so that their padding doesn't overflow the list. A Set's rows, and an artist songs page's, are centred in their rows when there are too few to be as tall as the album's image. (done 2026-12-12)
    9. Queue header and Sets: on phones, the queue's header and its actions are larger, and the header keeps its height without actions, such as while the queue is empty, as the hidden toggle stays as tall as them without any width. The images beside albums' tracks, in a Set and on an artist songs page, are smaller on phones. A Set's artists are headed by their stylised names, on desktops too, as on their pages but shorter, or their names without them, above their albums rather than beside them. The button that removes an artist is over their name's corner, as an album's is over its image's. (done 2026-12-13)
    10. Library selection padding: on phones, the library selection screen has padding at its sides, as filling the screen, like the panes, took the place of its narrower width. (done 2026-12-16)
    11. Scroll on Back: Back, on desktops too, returns to where the previous page was scrolled, once it has read enough to reach there. Each page records how far it is scrolled in the navigation history, and on Back tries again whenever its contents change size, so the History tab keeps reading older plays until it gets there. (done 2026-12-16)
    12. Wrapping: titles in rows wrap, and their details are cut short with an ellipsis, on desktops too. Titles in grids, the now-playing panel and the queue's header stay on one line. Queue entries' details, the album artists and albums of List, query and History rows, and library paths are cut short, while the titles of History rows, of an entry's tracks in the queue, of playlists in Add to Playlist and of libraries wrap. History rows show the track's artist after the title, only where it differs from the album artist, as album pages do. (done 2026-12-16)
19. **Tweaks** (done 2026-12-21): small changes made as they came up:
    - Album backgrounds: an album's own `bg.jpg` or `bg.png`, in its directory, is shown on its page in place of the artist's background. (done 2026-12-17)
    - Un-minimising the window: showing or raising the window, such as from the tray, also un-minimises it, and left-clicking the tray icon restores a minimised window instead of hiding it. Wayland doesn't tell the app that its window is minimised, nor let it un-minimise it, so there this may not work, and the tray hides it as before. (done 2026-12-17)
    - No mug fallback: an artist without a mug shows the placeholder, in the Artists grid and on their songs page, rather than their icon or stylised name. (done 2026-12-17)
    - Double stop: two Stops through MPRIS within 500 ms, such as a double press of the media key, quit the app. The first still stops, and a third starts a new pair. MPRIS can't tell a key from another client, such as a desktop widget, so theirs count too, but the app's own Stop button doesn't. Desktop only. (done 2026-12-17)
    - No default tracklist: an album without one is no longer reported as a problem, so it gets no warning. Every track is still used in its place. (done 2026-12-17)
    - Long words: the titles that wrap, from milestone 18's wrapping step, break a word too long for the line anywhere, through `overflow-wrap: anywhere`, rather than letting it overflow. They break without a hyphen, as WebKitGTK only hyphenates with dictionaries in `/usr/share/hyphen`, which NixOS doesn't have, and soft hyphens added by the app would split ordinary words too. (done 2026-12-19)
    - Android notification falling behind: with the screen off, the WebView may stop running its timers for minutes at a time, so Dioxus's edits go unapplied, and Dioxus runs no tasks until they are. The app's view catches up as soon as it's shown, but the media notification, whose updates were a Dioxus task, stayed on an old track. The media controls now run on Android on a thread with a tokio runtime of their own, passing only failures back to Dioxus. Desktops keep them on Dioxus's runtime, as `hidden_frames.js` keeps it running while the window is hidden. (done 2026-12-19) Kept after "Android view freezing" below was fixed on 2026-12-21, as that was another cause: the WebView still stops its timers with the screen off, which `hidden_frames.js` can't stand in for, as its stand-ins are timers too. The thread also kept the notification up to date while the view was frozen.
    - Seek bar ball: the seek bar's ball is only shown while it's hovered, or while it's dragged on devices that can't hover, such as phones. The volume slider is unchanged. WebKit only lets the ball be styled once the whole slider is, so the seek bar is drawn by the stylesheet, its fill from a `--progress` variable that `SeekBar` sets. (done 2026-12-19)
    - Android logging: Android drops what's written to stdout and stderr, so `tracing`'s warnings and errors, such as Dioxus's, and panics, with their threads, go to Android's log under the tag `music-player`, through `android.util.Log` over JNI. Added to find why the app's view sometimes stops updating when the phone is unlocked, while playback, the notification and the app's buttons carry on. Dioxus's edits WebSocket reconnecting is suspected. It froze again with nothing logged, so a "logging to logcat" line at startup showed that lines do arrive, and was then removed, and `dioxus_desktop::edits` is logged down to trace, for its only line below warnings, a connection closing. That is kept only while the freeze is investigated, which is to resume. (done 2026-12-19) The freeze was found on 2026-12-21, and is fixed by "Android view freezing" below, after which the trace logging was removed the same day, leaving only warnings and errors again.
    - Optimistic seeking: once the seek bar is released, it shows the position sought until the player has handled the seek, rather than the old position flashing up meanwhile. It waits for `PlayerState::seeks` to change, which now also happens when a seek fails, so that the bar, and MPRIS clients, show the unchanged position again. (done 2026-12-19)
    - Hidden queue: on phones, the queue can also be hidden but for its header, at the bottom, with the full now-playing panel centred in the space above it, its title, details, buttons and seek bar larger, with more space between the cover, the track's details, the buttons and the seek bar. The panel and the queue grow and shrink between the modes, as the cover does between collapsed and expanded, and so do the larger parts, at the cover's pace. The queue grows from and shrinks to its header's height through `interpolate-size`, which older WebViews lack, so there it jumps. The title's and the buttons' sizes are now animated between collapsed and expanded too. Swipes step between hidden, collapsed and expanded: down from collapsed hides it, and up from hidden collapses it again. Back collapses it from hidden, as from expanded. The mode is saved as `queue.mode`, read from the old `queue.expanded` if it wasn't saved. Desktops never hide it. The tests build for Android again, as the one of how a short window overrides the queue's mode is only built for desktops. (done 2026-12-19) Since 2026-12-21, Stop and the settings toggle, marked `side`, stay at their collapsed size when hidden, centred beside the larger buttons.
    - Search: the Artists, Albums and Playlists tabs each get a search field, left of their sort menus or playlist filter, showing only the tiles whose titles contain the text, ignoring case. Only titles are matched: an artist's name, an album's title and a playlist's or query's name. Changing tab or going Back clears it, as does opening a page from the grid, so that Back returns to the whole grid, at its top. When nothing matches, the grid says so. The search lives in the `Navigator`, which clears it whenever it navigates. Since 2026-12-22, the search is 160 px wide on every tab, rather than stretching with the sort menus or the playlist filter where they have their own row, which made it a different size on each tab. On narrow screens, it still has a row of its own. Below the width where the sort menus get their own row, the search stretches with them, and on narrow screens, phones included, it has a row of its own above them. On phones, that row is hidden until a search button, at the start of the sort menus or playlist filter, shows it, with the field focused. The button hides it again, clearing the search, and navigating hides it too. (done 2026-12-20)
    - Tab bar classes: the playlist filter's choices and New, and an album's tracklist tabs, have classes of their own, rather than the tabs' `tab` with overrides, looking as they did. On phones, the filter is no longer as tall as the tabs, but as tall as the other tabs' sort menus. The tab bar's rows, wherever it wraps, are as far apart as its padding, 6 px rather than 4 px. (done 2026-12-20)
    - Thumbnails first: switching tabs showed every tile's original briefly, even with its thumbnail made, as each image showed the original until it had measured itself. An image whose box is sized by CSS, which is nearly all of them, now has no `src` until it has been measured, so the first image asked for is its thumbnail, with an empty box for a moment instead of the original. WebKitGTK draws an `img` without a `src` as a broken image, a white box, so those are hidden, through `visibility`, which keeps them laid out to be measured. Only the stylised names, whose boxes take the image's size, still show the original first, marked `sized_by_image`. A thumbnail that hasn't been made yet is still made while the request waits. Once an image has loaded, one of another size, such as after resizing the window, still loads out of sight before replacing it. (done 2026-12-20)
    - Loading spinner: while a page's rows are read, it shows a spinning ring in `--inf-blue1`, centred in the page, in place of "Loading...". In the Add to Playlist popup, the same spinner just has some room around it. The library selection screen and the History tab's marker for older plays still say "Loading...". (done 2026-12-21)
    - Android view freezing: the app's view sometimes stopped updating for good, usually when the phone was unlocked or the app returned to, while playback, the notification and the app's buttons carried on. Dioxus only renders when a `Poll` event reaches tao's event loop, which tao's Android loop only ran when Android's looper reported a wake. When another event, such as a lifecycle one, arrived at the same moment, the looper reported that in its place and dropped the wake, and as Dioxus's waker only fires once until Dioxus is next polled, nothing woke the loop again. The buttons still worked, as Dioxus handles the page's events on Android straight from the WebView, outside the loop. It was easily reproduced without the fix, and not with it. (done 2026-12-21)
      - tao 0.37.0 fixed it, by running user events whatever woke the loop, but Dioxus 0.7.10, the newest stable, allows only tao 0.34, as `^0.34.0` means below 0.35.0 before 1.0. Only Dioxus 0.8's alphas use tao 0.37, and an alpha isn't wanted.
      - So the fix is backported to tao 0.34.8, as `patches/tao-0.34.8-android-wake.patch`, rather than a copy of tao, so that the repository holds no more of tao's code than the change. The flake applies it, to `androidCrates`, every crate in `Cargo.lock` vendored by Nix, which the Android build commands give Cargo in place of crates.io, through dx's `--cargo-args`. That source replacement, rather than a `[patch]`, keeps `Cargo.lock` the same for desktop builds, which don't need the fix and use tao from crates.io as before.
      - Remove the patch, `androidCrates` and the `--cargo-args` once the app moves to a Dioxus that uses tao 0.37.0 or newer, such as Dioxus 0.8 once it's stable. If Dioxus 0.7 gets a release allowing a fixed tao first, that does too. Until then, if `Cargo.lock` moves tao off 0.34.8, the patch has to be remade for that version, and the crate's directory in the flake renamed.
20. **Playlist improvements** (started 2026-12-21, renamed 2026-12-22 from "Generated playlist images"): changes to playlists, queries and the Playlists tab, and to editing what is queued from them. It began with generated images, done 2026-12-21, and continues with smaller changes as they come up, listed after them.

    **Generated images** (done 2026-12-21): a playlist or query without an image of its own gets one made from its contents, a 2×2 grid of their covers, combined in Rust with `image` and saved, so that the Playlists tab only reads a file, as now, rather than reading every playlist and running every query. Decided 2026-12-21:
    - The covers are those of the first four distinct albums, in order: a List's entries as listed, and a query's results as returned. Tracks, whether in a playlist or a query's results, use their albums' covers.
    - A Set's are those of the four albums with the most of its tracks, most first, and albums with as many in library order (changed 2026-12-22, from its first four in library order). Tracks that aren't in the library aren't counted.
    - Albums without a cover, and missing entries, are skipped, and the next album is used instead.
    - With four covers, they fill the grid. With one, the image is just that cover. With two or three, the grid's remaining cells are the placeholder image.
    - The image is only made again when the playlist is edited, or the query is run, rather than whenever it's shown.
    - A query whose results are artists uses the mugs of its first four distinct artists in the same way, skipping those without one.
    - A chosen image always takes the generated one's place. Choosing one deletes the generated image, and removing it generates one straight away.
    - Generated images are kept with the chosen ones, next to the playlist's or query's file, named `<name>.generated.jpg`.
    - They are 768 px square JPEGs, so each cover in the grid is 384 px, and a single cover is 768 px.
    - Covers and mugs that aren't square are cropped from their centre to fill their cell. The placeholder's cells are just its background colour, for now, without its icon.
    - They are thumbnailed like covers, and so are chosen playlist and query images, as thumbnails are added to the playlists' and queries' sources. `image`'s `webp` feature is enabled, so that WebPs are thumbnailed too. SVGs are served as they are.
    - It's made in the background, after the edit or run that calls for it, so that neither waits for it.
    - Playlists and queries that exist before this milestone only get one at their next edit or run.
    - If it doesn't add much complexity, an edit or run that leaves the four images the same doesn't remake it. The paths of the four images are kept in the JPEG itself, in a minimal EXIF block's `ImageDescription`, one per line, rather than in a file beside it, and compared with those wanted.

    Steps (approved 2026-12-21), checking in after each:
    1. Thumbnails of playlist and query images, through the library's thumbnails, as the playlists' and queries' directories are within the library, at `thumbnails/<size>/.music-player/playlists/…`, so that removing stale thumbnails covers them too. WebP thumbnails. Tests. WebP thumbnails are lossless, as `image` only encodes those. Only images whose extension is resized ask for thumbnails, so SVGs never do. (done 2026-12-21)
    2. Making the image: the grid from up to four images, saved as `<name>.generated.jpg` with its sources in its EXIF, skipped if they are unchanged. It is renamed and deleted with its playlist or query, and choosing an image deletes it. Tests. `CoverGrid` takes the first four distinct images, by their paths within the library. Whether it's unchanged is found by comparing the EXIF block it would write with the file's, so nothing parses EXIF. Images that can't be read are left out, with the rest taking their places. With a chosen image, or no images, the generated one is removed rather than made. (done 2026-12-21)
    3. Making it in the background after each playlist edit, each query run, whether on its page or queued, and removing a chosen image. Every playlist or query image shows the chosen image, then the generated one, then the placeholder. Asked for centrally (approved 2026-12-21): edits, runs and removing a chosen image record an `ImageRequest` in the `Library`, which `SharedLibrary` takes after every query, while the library is still locked, and makes on a blocking thread of its own, one batch at a time, with later requests for an image replacing waiting ones. A request for a playlist or query that has since been renamed or deleted makes nothing. Whenever an image changes, `PlaylistChanges` counts a change, so that what shows them reads them again. Only a chosen image can be removed, so the remove button isn't shown for a generated one. The EXIF of the images' paths now always fits, and paths that aren't UTF-8 are written lossily, so that an image is never made again needlessly, which would have an open query page run its query over and over. (done 2026-12-21)

    **Further changes**, made as they came up:
    - Sets' generated images: a Set's image is of the four albums with the most of its tracks, rather than its first four in library order, as in the decisions above. (done 2026-12-22)
    - Saved playlist filter: the Playlists tab's filter is saved for each library, as `playlists.filter`, rather than every playlist being shown whenever the tab opens. The search isn't saved. See [Playlists tab](#playlists-tab). (done 2026-12-22)
    - Removing a track from a queue entry: each of an entry's tracks has a remove button, and its right-click menu can remove it too, leaving the rest as the same entry, with `Command::RemoveTrack`. Removing the current track moves on, and an entry's only track removes the entry. While a Set is open in place of the queue, it removes the track from the Set. This replaces the rule that an entry's tracks could only be changed once decomposed. See [Queue](#queue) in the playback model and the interface. (done 2026-12-22)
    - Icon-only New: the Playlists tab's New button uses Add to Playlist's `playlist-symbolic` icon, with the tooltip "New: create a playlist or query", styled like the sort direction buttons. (done 2026-12-22)
    - Search width: the search is 160 px wide on every tab, rather than stretching with the sort menus or the playlist filter where they have their own row, which made it a different size on each tab. (done 2026-12-22)
    - New follows the filter: while the filter shows only Lists, Sets or queries, New starts with that kind chosen, and with List otherwise. (done 2026-12-22)
21. **Windows support**: the app running on Windows, through WebView2. Covers:
    - Relative paths always stored and compared with `/`, as Windows joins them with `\`, which would break the identity of tracks, albums and artists, and history, saved queues and playlist entries. Contained in the path types, but it touches everything that identifies a track.
    - Media controls through Windows' own system media controls, in place of MPRIS.
    - The tray through Dioxus's `tray-icon`, which gets clicks on Windows.
    - A bundled icon set, as Windows has no freedesktop icon theme.
    - Notifications as Windows toasts, opening files, and the data directory in `%APPDATA%`.
    - Retesting what was built around WebKitGTK, such as `drag.js`, timers while hidden and hiding to the tray, and checking that wry's file drops don't get in the way of HTML dragging.

### Future, low priority

- Reconsider the fixed output sample rate. Left as it is for now (2026-12-09).
  - Now, everything is resampled to 44.1 kHz before it's queued, so playback is always gapless, but tracks at other rates, such as the 48 kHz MP3s of *Future Present Past*, aren't played at their own rate.
  - The alternative is to play each track at its own rate. An output has only one rate, so changing it means closing the stream and opening another, which leaves a brief silence, or maybe a click, between tracks whose rates differ. Albums nearly always have one rate, so they would stay gapless.
  - PipeWire may resample anyway, unless it's set up to allow the track's rate at the device, in which case the alternative would add the silence without changing what's heard.

## Collection reference (2026-12-01)

Only a snapshot. The app shouldn't depend on these numbers.

- 71 albums, 928 FLACs and 4 MP3s, about 24 GB.
- All FLACs are 44.1 kHz, 16-bit stereo.
- Every album has a default tracklist and 13 have alternates. No tracklist repeats a track, and every entry resolves.
- *Songs for the Deaf* has a track 0.
- Five albums have a directory name that differs from the title tag.
- The MP3s are all *Future Present Past* at 48 kHz, and have title, album, artist, Album Artist, track and date tags. Their durations from `lofty` are about 45 ms longer than from `ffprobe`, which hasn't been investigated.
- A scan takes about 70 ms in release, or 150 ms in debug, with the files cached by the OS.
