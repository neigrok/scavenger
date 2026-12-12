-- Findings list in the order they became ready, by posted_seq, whole or under one filter each. The list of
-- all of them reads the unique index on posted_seq.
CREATE INDEX findings_by_order ON slots (order_id, posted_seq) WHERE posted_seq IS NOT NULL;
CREATE INDEX findings_by_finder ON slots (holder, posted_seq) WHERE posted_seq IS NOT NULL;
CREATE INDEX findings_by_ref ON slots (ref, posted_seq) WHERE posted_seq IS NOT NULL;
