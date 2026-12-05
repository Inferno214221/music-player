-- This query lists the first 100 tracks in the library, in order.
-- Rows are tracks, albums or artists, decided by the primary key included in
-- the query. If multiple of these fields are included, they are checked in
-- this order: track_path, album_dir then artist_dir.
SELECT track.track_path
FROM track
JOIN album ON album.album_dir = track.album_dir
JOIN artist ON artist.artist_dir = album.artist_dir
ORDER BY
    artist.sort_name, artist.artist_dir,
    coalesce(album.original_date, album.date), album.title, album.album_dir,
    track.disc_number, track.track_number, track.track_path
LIMIT 100;