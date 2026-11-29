-- The Steam app id that admitted a registration. It is the id whose manifest
-- named this installation, not merely the title's first declared id, so a
-- title with several store ids keeps the one the library actually matched.
ALTER TABLE installations ADD COLUMN steam_app_id INTEGER CHECK (
    steam_app_id IS NULL OR (steam_app_id > 0 AND steam_app_id <= 4294967295)
);
