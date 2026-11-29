-- The Steam app id that admitted a registration. It is the id whose manifest
-- named this installation, not merely the title's first declared id, so a
-- title with several store ids keeps the one the library actually matched.
ALTER TABLE installations ADD COLUMN steam_app_id INTEGER CHECK (
    steam_app_id IS NULL OR (steam_app_id > 0 AND steam_app_id <= 4294967295)
);

-- Rows registered before this column existed carry a verified library and a
-- built-in game key but no id. Restore the exact historical id for each such
-- title so settings, launches and prefix saves keep resolving after the
-- upgrade. A key outside this list keeps NULL: no runtime guess is recorded.
UPDATE installations SET steam_app_id = 489830
 WHERE game_key = 'skyrim_se' AND steamapps IS NOT NULL;
UPDATE installations SET steam_app_id = 22320
 WHERE game_key = 'morrowind_openmw' AND steamapps IS NOT NULL;
