-- The name of a queued List or Set when it was queued, as its file name can differ.

ALTER TABLE queue_entry ADD COLUMN
    name            TEXT;                           -- Null for other kinds of item.
