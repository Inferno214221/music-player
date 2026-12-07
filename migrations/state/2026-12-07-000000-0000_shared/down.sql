ALTER TABLE playback ADD COLUMN
    volume          REAL    NOT NULL DEFAULT 1.0 CHECK (volume BETWEEN 0 AND 1);

CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'artists.primary'. Not checked.
    value           TEXT    NOT NULL                -- Read by the interface, which falls back to a default.
) STRICT;
