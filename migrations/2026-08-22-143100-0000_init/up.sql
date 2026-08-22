-- Your SQL goes here
CREATE TABLE track (
    file            TEXT PRIMARY KEY    NOT NULL,
    duration        INTEGER             NOT NULL,

    title           TEXT                NOT NULL,
    album           TEXT                NOT NULL,
    album_artist    TEXT                NOT NULL,
    artists_joined  TEXT                NOT NULL,
    -- artists

    track_num       INTEGER,
    disc_num        INTEGER,
    mb_id           TEXT,

    FOREIGN KEY (album, album_artist) REFERENCES release (title, artist),
    FOREIGN KEY (album_artist) REFERENCES album_artist (name)
);

CREATE TABLE release (
    title           TEXT                NOT NULL,
    artist          TEXT                NOT NULL,
    
    dir             TEXT                NOT NULL,
    -- tracklists

    og_date         DATE,
    date            DATE,
    rel_type        TEXT,
    media           TEXT,

    track_count     INTEGER,
    disc_count      INTEGER,
    mb_id           TEXT,

    FOREIGN KEY (artist) REFERENCES album_artist(name),
    PRIMARY KEY (title, artist)
);

CREATE TABLE album_artist (
    name            TEXT PRIMARY KEY    NOT NULL,
    sort_name       TEXT,
    dir             TEXT,
    mb_id           TEXT
);


CREATE TABLE artist (
    name            TEXT PRIMARY KEY    NOT NULL,
    sort_name       TEXT,
    mb_id           TEXT
);