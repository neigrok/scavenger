-- What a finder's look keeps missing, when that is how its last word on it went. Empty once it has looked through all of
-- it, and looked_at is the time of that last word.
ALTER TABLE offers ADD COLUMN missed text;
ALTER TABLE offers ADD CHECK (missed IS NULL OR looked_at IS NOT NULL);
