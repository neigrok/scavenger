-- A ready slot is a finding. It keeps the envelope it was sealed with in columns, and posted_seq, the seq
-- of its finding.posted: the event commits with the slot, so the key is checked when they commit.
ALTER TABLE slots
    ADD COLUMN observed_at timestamptz,
    ADD COLUMN title text,
    ADD COLUMN url text,
    ADD COLUMN ref text,
    ADD COLUMN posted_seq bigint UNIQUE REFERENCES events DEFERRABLE INITIALLY DEFERRED,
    ADD CHECK ((state = 'ready') = (observed_at IS NOT NULL AND title IS NOT NULL AND posted_seq IS NOT NULL)),
    ADD CHECK (state = 'ready' OR (url IS NULL AND ref IS NULL));

-- The role a finding's envelope gave the file, if any.
ALTER TABLE slot_files ADD COLUMN role text;
