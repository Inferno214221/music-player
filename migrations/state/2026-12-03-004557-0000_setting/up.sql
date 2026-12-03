-- Choices made in the interface, such as how a grid is sorted.

CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'artists.primary'. Not checked.
    value           TEXT    NOT NULL                -- Read by the interface, which falls back to a default.
) STRICT;
