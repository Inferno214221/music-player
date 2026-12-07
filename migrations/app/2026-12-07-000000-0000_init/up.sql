-- app.sqlite: what is shared between libraries.

-- Choices shared between libraries, such as the sidebar's width, and the volume. Those that belong
-- to a library are in its state.sqlite, in a table of the same name and columns.
CREATE TABLE setting (
    name            TEXT    NOT NULL PRIMARY KEY,   -- Such as 'sidebar.width'. Not checked.
    value           TEXT    NOT NULL                -- Read by the app, which falls back to a default.
) STRICT;

-- The libraries that the app knows, by their roots.
CREATE TABLE library (
    root            TEXT    NOT NULL PRIMARY KEY,   -- Absolute, but not canonicalised.
    -- Whether it's open, or was when the app last closed, so that it's reopened at startup.
    is_open         INTEGER NOT NULL CHECK (is_open IN (0, 1)),
    -- A name chosen by the user. Without one, the library is called by its directory's name.
    name            TEXT    CHECK (name <> '')
) STRICT;

-- At most one library is open.
CREATE UNIQUE INDEX library_open ON library (is_open) WHERE is_open;
