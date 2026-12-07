-- The libraries that the app knows, by their roots.

CREATE TABLE library (
    root            TEXT    NOT NULL PRIMARY KEY,   -- Absolute, but not canonicalised.
    -- Whether it's open, or was when the app last closed, so that it's reopened at startup.
    is_open         INTEGER NOT NULL CHECK (is_open IN (0, 1))
) STRICT;

-- At most one library is open.
CREATE UNIQUE INDEX library_open ON library (is_open) WHERE is_open;
