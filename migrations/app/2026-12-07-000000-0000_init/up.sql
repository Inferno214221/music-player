-- Choices shared between libraries, such as how a grid is sorted, and the volume.

CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'artists.primary'. Not checked.
    value           TEXT    NOT NULL                -- Read by the app, which falls back to a default.
) STRICT;
