-- Draft of history.sqlite, which is permanent. Attached to queries as "history".

-- One row for each playthrough, added only at the end.
CREATE TABLE history (
    history_id      INTEGER NOT NULL PRIMARY KEY,
    track_path      TEXT   NOT NULL,   -- Not a foreign key, because the track can be missing.
    played_at       TEXT    NOT NULL    -- When it was recorded, in UTC: YYYY-MM-DD HH:MM:SS
) STRICT;

CREATE INDEX history_track_path ON history (track_path);
CREATE INDEX history_played_at ON history (played_at);
