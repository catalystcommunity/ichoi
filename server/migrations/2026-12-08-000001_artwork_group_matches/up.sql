-- The new matcher can identify partial rips and tracks with guest credits.
UPDATE albums SET art_checked = 0
WHERE art_checked = 1 AND has_cover_art = 0 AND artist_id IS NOT NULL
  AND id IN (
    SELECT album_id FROM tracks
    WHERE library_id = 'lib:music'
    GROUP BY album_id
    HAVING count(*) >= 3 OR max(
      lower(title) GLOB '*[^a-z]feat[^a-z]*'
      OR lower(title) GLOB '*[^a-z]featuring[^a-z]*'
      OR lower(title) GLOB '*[^a-z]ft[^a-z]*'
    )
  )
  AND NOT EXISTS (
    SELECT 1 FROM artwork WHERE kind = 'album' AND target_id = albums.id
  )
  AND NOT EXISTS (
    SELECT 1 FROM artwork_catalog WHERE album_id = albums.id AND lookup_title = ''
  );
