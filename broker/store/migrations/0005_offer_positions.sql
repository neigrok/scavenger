-- Offers list in the order they were made: an order's audience in registration order, then each late offer.
ALTER TABLE offers ADD COLUMN position bigint GENERATED ALWAYS AS IDENTITY UNIQUE;
