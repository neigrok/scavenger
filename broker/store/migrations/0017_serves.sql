-- An order placed in service of another names it: the counterparty that placed it took that one, and ends what serves
-- it when it ends. An order placed on its own, or as a schedule's run, serves none.
ALTER TABLE orders ADD COLUMN serves uuid REFERENCES orders;

CREATE INDEX orders_serving ON orders (serves, position) WHERE serves IS NOT NULL;
