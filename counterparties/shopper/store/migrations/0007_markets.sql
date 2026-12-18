-- what the things of a segment are offered for, as each finder told it last: where its finding is at the broker, which
-- keeps its files; kept for every errand that names the segment. Times are in milliseconds
CREATE TABLE markets (
    segment TEXT NOT NULL,
    finder TEXT NOT NULL,
    title TEXT NOT NULL,
    found_order TEXT NOT NULL,
    found_slot INTEGER NOT NULL,
    told_at INTEGER NOT NULL,
    PRIMARY KEY (segment, finder)
);
