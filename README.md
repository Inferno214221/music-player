# Music Player (Name TBD)

Firstly, this software is almost entirely vibe coded. I designed and reviewed the result, but close to 100% of the code was written by Claude (Opus 5.5).

This music player, was designed with the intent to produce a powerful but intuitive way to listen to music in your collection. Operating entirely offline, it uses your local collection and metadata, expecting a format similar to the one produced using [`whipper`](https://github.com/whipper-team/whipper) and Music Brainz Picard.

This app aims to combine all of the benefits of streaming with those of a CD collection and six stacker:
Streaming:
- Portable playback.
- Advanced queue control.
- Play history.
- Libraries, sets and SQL queries.
- Artist images.

- Complete control over release versions and tracklists.
  - Deluxe versions and extras are optional, not forced.
- Queue and group albums as their own item.

## Main Features

- Queue
  - Nothing deletes you queue unless explicitly cleared, the default action in all places appends to the end.
  - Queuing an album or artist doesn't split the collection into tracks until you can it to. Queue and order music by albums.
- Local Metadata and Images
  - All information about albums and tracks is stored locally, as tagged by MusicBrainz Picard or similar. Accurately represent different release versions, sort by original release date, or include multiple tracklists.
  - Uses images from your computer. Avoid poor quality publisher-provided images.
  - Toggle between embedded images and those included for the album, allowing for track specific images.
- Playlists
  - Define playlists as regular ordered lists, automatically sorted sets of tracks, or dynamic SQL queries run on your collection.
  - Open in the sidebar to replace your queue with a playlist for simultaneous playback and editing.

## Regular Music Player Features

- Suspend to tray with background playback.
- Group music by artist or album with various sort options.
- Media key support.
- Play history (queryable).
- Drag and drop reordering of playlists and queues.
- Responsive UI.
- Shuffle album, artist or playlists.

## Screenshots

![](./screenshots/artists.png)
**All Artists**

![](./screenshots/albums.png)
**All Albums**

![](./screenshots/artist.png)
**Artist**

![](./screenshots/artist-all-tracks.png)
**All Tracks by Artist**

![](./screenshots/album.png)
**Album**

![](./screenshots/htoa.png)
**Tracklists (HTOA)**

![](./screenshots/hidden-track.png)
**Tracklists (Hidden Track)**

![](./screenshots/list.png)
**Ordered List**

![](./screenshots/set.png)
**Sorted Set**

![](./screenshots/query.png)
**SQL Query**

![](./screenshots/tray.png)
**Tray Icon**