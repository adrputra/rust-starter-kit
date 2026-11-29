CREATE TABLE outbox (
    seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id UUID NOT NULL,
    event_type TEXT NOT NULL,
    payload JSONB NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL,
    available_at TIMESTAMPTZ NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    locked_by TEXT,
    locked_until TIMESTAMPTZ,
    processed_at TIMESTAMPTZ,
    dead_at TIMESTAMPTZ,
    last_error TEXT
);

CREATE INDEX outbox_due_idx ON outbox (available_at, seq)
    WHERE processed_at IS NULL AND dead_at IS NULL;
