-- The settings and the volume are shared between libraries, so they moved to app.sqlite. Their
-- values here are dropped, rather than moved, so each starts again from its default.

DROP TABLE setting;

ALTER TABLE playback DROP COLUMN volume;
