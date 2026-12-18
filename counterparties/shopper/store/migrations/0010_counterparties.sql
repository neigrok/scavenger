-- whoever found a candidate, or told a segment's market, is a counterparty at the broker now
ALTER TABLE candidates RENAME COLUMN finder TO counterparty;
ALTER TABLE markets RENAME COLUMN finder TO counterparty;
