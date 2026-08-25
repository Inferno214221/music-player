-- Your SQL goes here
CREATE TABLE album_artist (
    name            TEXT PRIMARY KEY    NOT NULL,
    sort_name       TEXT,
    dir             TEXT                NOT NULL,
    mb_id           TEXT
);

CREATE TABLE artist (
    name            TEXT PRIMARY KEY    NOT NULL,
    sort_name       TEXT,
    mb_id           TEXT
);

CREATE TABLE release (
    title           TEXT    NOT NULL,
    artist          TEXT    NOT NULL,
    dir             TEXT    NOT NULL,

    og_date         DATE,
    date            DATE,
    rel_type        TEXT,
    media           TEXT,

    track_count     INT,
    disc_count      INT,
    mb_id           TEXT,

    FOREIGN KEY (artist) REFERENCES album_artist (name),
    PRIMARY KEY (title, artist)
);

CREATE TABLE track (
    file            TEXT PRIMARY KEY    NOT NULL,
    duration        BIGINT              NOT NULL,

    title           TEXT                NOT NULL,
    album           TEXT                NOT NULL,
    album_artist    TEXT                NOT NULL,
    artists_joined  TEXT                NOT NULL,

    track_num       INT,
    disc_num        INT,
    mb_id           TEXT,

    FOREIGN KEY (album, album_artist)   REFERENCES release (title, artist),
    FOREIGN KEY (album_artist)          REFERENCES album_artist (name)
);

CREATE TABLE track_artists (
    track           TEXT REFERENCES track(file)     NOT NULL,
    artist          TEXT REFERENCES artist(name)    NOT NULL,
    
    PRIMARY KEY (track, artist)
);

CREATE TABLE tracklist (
    file            TEXT PRIMARY KEY                NOT NULL,
    release         TEXT REFERENCES release (title) NOT NULL
);

CREATE TABLE tracklist_tracks (
    list            TEXT REFERENCES tracklist (file)    NOT NULL,
    track           TEXT REFERENCES track (file),

    PRIMARY KEY (list, track)
);