ALTER TABLE artwork_catalog ADD COLUMN lookup_title TEXT;
-- Reconsider misses from the edition-only matcher once after upgrade.
UPDATE albums SET art_checked=0 WHERE has_cover_art=0;
