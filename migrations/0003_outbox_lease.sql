ALTER TABLE outbox ADD COLUMN lease_id UUID;

CREATE INDEX outbox_dead_idx ON outbox (dead_at) WHERE dead_at IS NOT NULL;
