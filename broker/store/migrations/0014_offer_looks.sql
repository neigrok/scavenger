-- When a finder that said yes had first looked through all its place has for the order. One that never said so
-- leaves it empty.
ALTER TABLE offers ADD COLUMN looked_at timestamptz;
ALTER TABLE offers ADD CHECK (looked_at IS NULL OR answer IS NOT DISTINCT FROM 'yes');
