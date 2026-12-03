-- The volume, which is saved with the playback position.

ALTER TABLE playback ADD COLUMN
    volume          REAL    NOT NULL DEFAULT 1.0 CHECK (volume BETWEEN 0 AND 1);
