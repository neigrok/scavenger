-- content is the JSON text as the seeker sent it; content_canonical is the same JSON with keys sorted and
-- numbers written by value, so a repeat compares by meaning. ended is written once, when the order ends;
-- until then its state is judged by the clock against active_until, which is also when an expired order
-- ended.
CREATE TABLE orders (
    id uuid PRIMARY KEY,
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    seeker text NOT NULL,
    published_at timestamptz NOT NULL,
    active_until timestamptz NOT NULL,
    content json NOT NULL,
    content_canonical text NOT NULL,
    ended text CHECK (ended IN ('expired', 'cancelled')),
    ended_at timestamptz,
    CHECK ((ended IS NULL) = (ended_at IS NULL)),
    CHECK (ended IS DISTINCT FROM 'expired' OR ended_at = active_until)
);

CREATE INDEX orders_by_seeker ON orders (seeker, position);
CREATE INDEX orders_due ON orders (active_until) WHERE ended IS NULL;

-- One offer per order and finder. Its answer is written once.
CREATE TABLE offers (
    order_id uuid NOT NULL REFERENCES orders,
    finder text NOT NULL REFERENCES finders,
    offered_at timestamptz NOT NULL,
    answer text CHECK (answer IN ('yes', 'no')),
    reason text,
    answered_at timestamptz,
    PRIMARY KEY (order_id, finder),
    CHECK ((answer IS NULL) = (answered_at IS NULL))
);

CREATE INDEX offers_by_finder ON offers (finder, order_id);
