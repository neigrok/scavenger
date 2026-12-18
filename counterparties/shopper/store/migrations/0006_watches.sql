-- an errand goes on looking after its answer while it is watched: its watch, and the round of choosing it is in, are
-- read by the errand alone, so they are JSON; watching tells the watched ones among a person's open errands
ALTER TABLE errands ADD COLUMN watch TEXT;
ALTER TABLE errands ADD COLUMN round TEXT;
ALTER TABLE errands ADD COLUMN watching INTEGER NOT NULL DEFAULT 0 CHECK (watching IN (0, 1));

-- a step to sift, compare or answer is for a round of choosing: 0 is the first since the goal last changed
ALTER TABLE steps ADD COLUMN round INTEGER NOT NULL DEFAULT 0;
