-- A list grows only at its end. Writes apply one at a time, so an identity column numbers rows in the order
-- their transactions commit, whatever the clock said.
ALTER TABLE finders ADD COLUMN position bigint GENERATED ALWAYS AS IDENTITY UNIQUE;

DROP INDEX finders_in_registration_order;
