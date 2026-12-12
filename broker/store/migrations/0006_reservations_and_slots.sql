-- Each order hands out slot numbers from its own counter, 1, 2, 3…, across all its finders.
ALTER TABLE orders ADD COLUMN next_slot bigint NOT NULL DEFAULT 1 CHECK (next_slot >= 1);

-- A reservation is one finder's request for count numbers on one order, kept so a repeat gets the same ones.
CREATE TABLE reservations (
    id uuid PRIMARY KEY,
    order_id uuid NOT NULL,
    finder text NOT NULL,
    first_slot bigint NOT NULL CHECK (first_slot >= 1),
    count integer NOT NULL CHECK (count BETWEEN 1 AND 1000),
    reserved_at timestamptz NOT NULL,
    FOREIGN KEY (order_id, finder) REFERENCES offers
);

-- A slot is one numbered place for a finding. It is open until it becomes ready, is released, or expires
-- with its order; closed_at says when it stopped being open. A number is never handed out twice.
CREATE TABLE slots (
    order_id uuid NOT NULL REFERENCES orders,
    n bigint NOT NULL CHECK (n >= 1),
    holder text NOT NULL,
    reservation uuid NOT NULL REFERENCES reservations,
    state text NOT NULL CHECK (state IN ('open', 'ready', 'released', 'expired')),
    reserved_at timestamptz NOT NULL,
    closed_at timestamptz,
    PRIMARY KEY (order_id, n),
    CHECK ((state = 'open') = (closed_at IS NULL))
);

CREATE INDEX slots_by_holder ON slots (order_id, holder, n);
CREATE INDEX slots_open ON slots (order_id) WHERE state = 'open';
