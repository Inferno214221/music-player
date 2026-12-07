-- state.sqlite: a library's queue, playback position and its own settings.

CREATE TABLE queue_entry (
    entry           INTEGER NOT NULL PRIMARY KEY,   -- From 0, in order.
    kind            TEXT    NOT NULL,               -- Such as 'album'. Not checked, so it can be added to.
    path            TEXT    NOT NULL,               -- What the item refers to, depending on its kind.
    cursor          INTEGER NOT NULL CHECK (cursor >= 0),
    -- The name of a queued List or Set when it was queued, as its file name can differ. Null for
    -- other kinds of item.
    name            TEXT
) STRICT;

-- The modifiers wrapping an entry's item.
CREATE TABLE queue_modifier (
    entry           INTEGER NOT NULL REFERENCES queue_entry (entry),
    depth           INTEGER NOT NULL,               -- From 0, with the innermost first.
    modifier        TEXT    NOT NULL,               -- Such as 'shuffled'.

    PRIMARY KEY (entry, depth)
) STRICT;

-- The tracks that an entry yielded when it was queued.
CREATE TABLE queue_track (
    entry           INTEGER NOT NULL REFERENCES queue_entry (entry),
    position        INTEGER NOT NULL,               -- From 0, in order.
    track_path      TEXT    NOT NULL,

    PRIMARY KEY (entry, position)
) STRICT;

-- A single row.
CREATE TABLE playback (
    id              INTEGER NOT NULL PRIMARY KEY CHECK (id = 0),
    entry           INTEGER,                        -- The current entry, or null at the end.
    position_ms     INTEGER NOT NULL CHECK (position_ms >= 0),
    recorded        INTEGER NOT NULL CHECK (recorded IN (0, 1)) -- Whether it is in the history yet.
) STRICT;

INSERT INTO playback VALUES (0, NULL, 0, 0);

-- Choices that belong to the library, such as how its grids are sorted. Those shared between
-- libraries are in app.sqlite, in a table of the same name and columns.
CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'artists.primary'. Not checked.
    value           TEXT    NOT NULL                -- Read by the app, which falls back to a default.
) STRICT;
