-- size is the byte length of data as clients read it: a page of events stops at a byte budget by summing
-- sizes, without reading the data of the events it leaves out.
ALTER TABLE events ADD COLUMN size integer;
UPDATE events SET size = octet_length(data::text);
ALTER TABLE events ALTER COLUMN size SET NOT NULL;
