-- The open tab and how the grids are sorted now belong to each library, in its state.sqlite, so
-- they're no longer read from here. They're dropped rather than moved, as which library they were
-- chosen for isn't known.

DELETE FROM setting WHERE name = 'tab' OR name LIKE 'artists.%' OR name LIKE 'albums.%'
    OR name LIKE 'artist\_albums.%' ESCAPE '\';
