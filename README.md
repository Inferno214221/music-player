# Music Player (Name TBD)

Firstly, this software is almost entirely vibe coded. I designed and reviewed the result, but close to 100% of the code was written by Claude (Opus 5.5).

This music player, was designed with the intent to produce a powerful but intuitive way to listen to music in your collection. Operating entirely offline, it uses your local collection and metadata, expecting a format similar to the one produced using [`whipper`](https://github.com/whipper-team/whipper) and Music Brainz Picard. It aims to combine all of the benefits of streaming with those of a CD collection and six stacker, with an interface heavily inspired by [Sayonara Player](https://sayonara-player.com/) and YouTube Music. Supports Linux and Android.

## Notable Features

- Queue items as an album and not split until asked.
- The queue is not deleted unless explicitly cleared.
- The default action for tracks is to append them to the end of the queue.
- All metadata and images are sourced from your local collection, completely offline.
- Supports multiple tracklists per album for representing hidden tracks, extras or similar.
- As well as regular ordered lists, playlists can be defined as automatically sorted, deduplicated sets of tracks.
- Create and execute SQL queries directly within the application. 
- Open playlists as a replacement for the queue, allowing quick edits and simultaneous playback.
- Suspend to tray with album art, media key controls, including double-stop for quit.
- Time-synced lyrics from `lrc` files or scanned booklet images.

## Other Features

- Group music by artist or album with various sort options.
- Play history (queryable).
- Drag and drop reordering of playlists and queues.
- Responsive UI.
- Shuffle album, artist or playlists.

## Notably Excluded Features

- Attempting to queue music and accidentally interrupting the current track's playback.
- Clearing the entire queue by clicking on a track.
- Attempting to play an album and being presented only with a deluxe version or similar with an incorrect tracklist.

## Screenshots

### All Artists
![](./screenshots/artists.png)

### All Albums
![](./screenshots/albums.png)

### Artist
![](./screenshots/artist.png)

### All Tracks by Artist
![](./screenshots/artist-all-tracks.png)

### Album
![](./screenshots/album.png)

### Tracklists (HTOA)
![](./screenshots/htoa.png)

### Tracklists (Hidden Track)
![](./screenshots/hidden-track.png)

### Ordered List
![](./screenshots/list.png)

### Sorted Set
![](./screenshots/set.png)

### SQL Query
![](./screenshots/query.png)

### Lyrics
![](./screenshots/lyrics.png)

### Lyrics (Booklet Page)
![](./screenshots/booklet.png)

### Tray Icon
![](./screenshots/tray.png)