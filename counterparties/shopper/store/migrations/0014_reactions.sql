-- an answer may be a reaction on the message it answers, with words or without
ALTER TABLE answers ADD COLUMN reaction TEXT;
