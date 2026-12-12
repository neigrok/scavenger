-- A finding keeps its order's series, as finding.posted reports it, so findings of a series read through
-- their own index, however many orders the series has published.
ALTER TABLE slots ADD COLUMN series uuid;
UPDATE slots SET series = orders.series FROM orders WHERE slots.order_id = orders.id AND slots.posted_seq IS NOT NULL;
ALTER TABLE slots ADD CHECK (series IS NULL OR posted_seq IS NOT NULL);
CREATE INDEX findings_by_series ON slots (series, posted_seq) WHERE posted_seq IS NOT NULL;
