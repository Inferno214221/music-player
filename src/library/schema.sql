-- The library's database, which is rebuilt from its files by every scan.
--
-- All paths are relative to the library root, and those named _path or _dir identify rows. Dates are
-- text, as YYYY, YYYY-MM or YYYY-MM-DD, so they sort correctly as they are.

-- Album artists only.
CREATE TABLE artist (
    artist_dir      TEXT    NOT NULL PRIMARY KEY,       -- Artist
    name            TEXT    NOT NULL,
    sort_name       TEXT    NOT NULL COLLATE NOCASE,    -- The same as name if there is no tag.

    mug             TEXT,
    background      TEXT,
    stylised_name   TEXT,
    icon            TEXT
) STRICT;

CREATE TABLE album (
    album_dir       TEXT    NOT NULL PRIMARY KEY,       -- Artist/Album
    artist_dir      TEXT    NOT NULL REFERENCES artist (artist_dir),
    title           TEXT    NOT NULL,
    original_date   TEXT,
    date            TEXT,
    media           TEXT,
    cover           TEXT,
    background      TEXT,                               -- Shown in place of the artist's.
    -- In the default tracklist, or every track if there isn't one.
    track_count     INTEGER NOT NULL CHECK (track_count >= 0)
) STRICT;

CREATE TABLE track (
    track_path      TEXT    NOT NULL PRIMARY KEY,       -- Artist/Album/file
    album_dir       TEXT    NOT NULL REFERENCES album (album_dir),
    artist_dir      TEXT    NOT NULL REFERENCES artist (artist_dir),
    title           TEXT    NOT NULL,
    artist_text     TEXT    NOT NULL,                   -- ARTIST, for display.
    disc_number     INTEGER CHECK (disc_number >= 0),
    track_number    INTEGER CHECK (track_number >= 0),  -- Can be 0.
    duration_ms     INTEGER NOT NULL CHECK (duration_ms >= 0)
) STRICT;

-- RELEASETYPE, which can have several values.
CREATE TABLE album_type (
    album_dir       TEXT    NOT NULL REFERENCES album (album_dir),
    release_type    TEXT    NOT NULL,

    PRIMARY KEY (album_dir, release_type)
) STRICT;

-- ARTISTS, which can have several values. Not linked to the artist table.
CREATE TABLE track_artist (
    track_path      TEXT    NOT NULL REFERENCES track (track_path),
    name            TEXT    NOT NULL,

    PRIMARY KEY (track_path, name)
) STRICT;

-- PERFORMER, which can have several values, split on semicolons and with their roles removed.
CREATE TABLE track_performer (
    track_path      TEXT    NOT NULL REFERENCES track (track_path),
    name            TEXT    NOT NULL,

    PRIMARY KEY (track_path, name)
) STRICT;

CREATE TABLE tracklist (
    tracklist_path  TEXT    NOT NULL PRIMARY KEY,       -- Artist/Album/file.m3u
    album_dir       TEXT    NOT NULL REFERENCES album (album_dir),
    name            TEXT    NOT NULL,                   -- The file name, without its extension.
    is_default      INTEGER NOT NULL CHECK (is_default IN (0, 1)),
    -- For a default, the first other tracklist by name with the same tracks in the same order.
    same_as        TEXT    REFERENCES tracklist (tracklist_path) DEFERRABLE INITIALLY DEFERRED,

    CHECK (is_default OR same_as IS NULL)
) STRICT;

CREATE TABLE tracklist_track (
    tracklist_path  TEXT    NOT NULL REFERENCES tracklist (tracklist_path),
    position        INTEGER NOT NULL CHECK (position >= 1),
    track_path      TEXT    NOT NULL REFERENCES track (track_path),

    PRIMARY KEY (tracklist_path, position)
) STRICT;

-- The tracks of Lists and Sets, in their order, without entries that aren't in the library.
CREATE TABLE playlist_track (
    playlist        TEXT    NOT NULL,                   -- The List's or Set's name.
    position        INTEGER NOT NULL CHECK (position >= 1),
    track_path      TEXT    NOT NULL REFERENCES track (track_path),

    PRIMARY KEY (playlist, position)
) STRICT;

CREATE INDEX album_artist_dir ON album (artist_dir);
CREATE INDEX track_album_dir ON track (album_dir);
CREATE INDEX track_artist_dir ON track (artist_dir);
CREATE INDEX track_artist_name ON track_artist (name);
CREATE INDEX track_performer_name ON track_performer (name);
CREATE INDEX tracklist_track_track_path ON tracklist_track (track_path);
CREATE INDEX playlist_track_track_path ON playlist_track (track_path);
-- At most one default for each album.
CREATE UNIQUE INDEX tracklist_default ON tracklist (album_dir) WHERE is_default;
