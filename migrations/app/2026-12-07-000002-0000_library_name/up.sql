-- A name chosen by the user. Without one, the library is called by its directory's name.

ALTER TABLE library ADD COLUMN name TEXT CHECK (name <> '');
