-- messages carry no buttons any more, so neither a listing's mark nor which message showed it is kept
DROP TABLE showings;
ALTER TABLE listings DROP COLUMN mark;
