-- Choices that belong to the library, such as how its grids are sorted. Those shared between
-- libraries are in app.sqlite, in a table of the same name and columns.

CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'artists.primary'. Not checked.
    value           TEXT    NOT NULL                -- Read by the app, which falls back to a default.
) STRICT;
