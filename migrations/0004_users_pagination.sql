CREATE INDEX users_tenant_created_at_idx
    ON users (tenant_id, created_at DESC, id DESC);
