# Rust starter kit — modular monolith on Axum + SQLx

A runnable reference implementation of `AGENTS.md`. One complete bounded context
(`users`) is wired through every layer, with the operational pieces a new service
actually needs: tenant-scoped queries, transactional outbox, JWT validation,
metrics, OpenAPI, container image, and CI.

## What is included

| Layer | Crate | Responsibility |
|---|---|---|
| Kernel | `shared-kernel` | `TenantId`/`UserId` newtypes, `Money`, `Clock`. No I/O. |
| Domain | `domain-user` | `User` aggregate, `Email`/`DisplayName` value objects, `UserRegistered` event, `EmailSender` port. No I/O. |
| Persistence | `infra-postgres` | SQLx pool, migrations, keyset-paginated reads, transactional outbox with lease fencing and retries. |
| Adapters | `infra-external` | SMTP implementation of `EmailSender`. |
| Edge | `api-server` | Axum router, JWT extractor, DTOs, OpenAPI, error mapping, metrics, outbox worker, bounded shutdown. |

### HTTP surface

| Method | Path | Notes |
|---|---|---|
| `GET` | `/healthz` | Liveness; no dependencies. |
| `GET` | `/readyz` | Readiness; checks PostgreSQL. |
| `GET` | `/metrics` | Prometheus text; refreshes outbox gauges before rendering. |
| `GET` | `/docs` | Swagger UI (unauthenticated; restrict at the ingress in production). |
| `GET` | `/api-docs/openapi.json` | Generated OpenAPI document. |
| `POST` | `/v1/users` | Creates a user and its outbox event in one transaction. |
| `GET` | `/v1/users?limit=&cursor=` | Newest-first keyset pagination, bounded `limit` (1–100). |
| `GET` | `/v1/users/{id}` | Tenant-scoped lookup. |

All `/v1` routes require `Authorization: Bearer <JWT>` and are scoped by the
token's tenant.

## Run locally

Requires Docker Compose. The stack starts PostgreSQL, Mailpit, and the API.

```bash
cp .env.example .env
docker compose up --build -d
```

The API applies `migrations/` on startup and exposes `http://localhost:3000`.
Follow logs with `docker compose logs -f api`; inspect delivered email at
<http://localhost:8025>.

To run the binary directly instead, start only the dependencies:

```bash
docker compose up -d postgres mailpit
cargo run -p api-server
```

Compilation does not require a database: `.cargo/config.toml` sets
`SQLX_OFFLINE=true` and the checked-in `.sqlx/` metadata is used. A malformed or
missing required environment variable fails startup with a typed error.

### Toolchain and IDEs

`rust-toolchain.toml` pins Rust 1.100.1 and installs `rust-src` plus
`rust-analyzer`; the workspace MSRV is 1.88 and is checked in CI. Rust-analyzer
needs standard-library sources: rustup gets them from the toolchain file, while
asdf-managed toolchains need `rust-src` installed separately for that toolchain.

### Mint a development token

```bash
cargo run -p api-server --example mint_token -- \
  11111111-1111-4111-8111-111111111111 \
  22222222-2222-4222-8222-222222222222
```

The first UUID is the authenticated caller, the second is the tenant. The token
is HS256, signed with `JWT_SECRET`, and carries `iss`/`aud` from `.env`. The API
validates signature, `exp`, `iss`, and `aud`, with `JWT_LEEWAY_SECONDS` of clock
skew. Production deployments should receive tokens from an identity provider;
this example is a local tool, not an HTTP login endpoint.

### Call the API

```bash
TOKEN="<token from mint_token>"

curl -sS -X POST http://localhost:3000/v1/users \
  -H "Authorization: Bearer $TOKEN" \
  -H "content-type: application/json" \
  -d '{"email":"ada@example.com","display_name":"Ada Lovelace"}'

curl -sS "http://localhost:3000/v1/users?limit=20" \
  -H "Authorization: Bearer $TOKEN"

curl -sS http://localhost:3000/v1/users/<user-id> \
  -H "Authorization: Bearer $TOKEN"
```

A successful create returns `201` and appends a `user.registered` event to the
outbox in the same transaction. The background worker leases it, sends the
welcome email, and marks it processed. Mailpit shows the message.

Pagination uses an opaque cursor from `next_cursor`; pass it back as `cursor`.
Responses include an `x-request-id` header, and every error is JSON with a stable
`error.code`.

## Design decisions worth knowing

- **Pure IDs, mapped at the persistence edge.** `shared-kernel` cannot depend on
  SQLx, and Rust's orphan rules forbid implementing `sqlx::Type` for its types in
  `infra-postgres`. Rows are decoded into raw-UUID structs and converted into
  domain values, which also re-validates stored data.
- **Transactions are visible at the call site.** There is no repository trait;
  the handler opens the transaction and passes `&mut *tx` through concrete
  functions so the user insert and outbox append commit together.
- **Outbox delivery is at-least-once and fenced.** Each claim receives a
  `lease_id`; completion, retry, and dead-letter updates require it, so a worker
  whose lease expired cannot overwrite the new owner's state. Batches are kept
  smaller than the lease window (`BATCH_SIZE = 4`, 120 s lease, 15 s SMTP
  timeout). Failures back off exponentially with jitter and are retired after
  `OUTBOX_MAX_ATTEMPTS`. Unsupported or malformed events go straight to the
  dead-letter state.
- **Outbox observability is a first-class endpoint.** `outbox_pending_events`,
  `outbox_dead_events`, and `outbox_oldest_pending_age_seconds` are refreshed on
  each scrape, alongside `http_requests_total` and request-duration histograms.
- **Tenant scoping is explicit.** Every user query filters by `tenant_id`. The
  relay claims outbox rows across tenants because it is a system process, not a
  tenant request.
- **Timestamps are microsecond precision.** The `time` crate is used end to end
  and `SystemClock` truncates to the precision PostgreSQL `timestamptz` stores,
  so domain values round-trip. (`cargo-deny` flags `chrono` as unmaintained.)
- **Errors cross the HTTP boundary once.** Domain and infrastructure errors stay
  semantic; `AppError` in `api-server` maps them to status codes and never leaks
  internal strings on `500`.
- **Edge limits are explicit.** 64 KiB JSON body limit, 10 s request timeout,
  request IDs on every request/response, optional JSON logs (`LOG_FORMAT=json`),
  and a bounded drain (`SHUTDOWN_TIMEOUT_SECONDS`).
- **The pool has bounded idle/lifetime and health-checks connections before
  acquisition.** If it is placed behind PgBouncer in transaction mode, disable
  SQLx's prepared-statement cache for that connection.
- **Keyset pagination, not offsets.** The list query orders by
  `(created_at DESC, id DESC)` and uses a composite index; the cursor is opaque
  to clients.
- **IDs are UUIDv7.** Time-ordered IDs improve index locality. The tradeoff is
  that creation time is visible in the identifier.
- **OpenAPI is generated from the handlers and DTOs.** Swagger UI and the JSON
  document are served by the API; keep handler annotations and routes in sync.

## Verification

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

export DATABASE_URL=postgres://postgres:postgres@localhost:5432/starter
cargo test --workspace --locked

cargo +1.88.0 check --workspace --all-targets --locked
SQLX_OFFLINE=false cargo sqlx prepare --check --workspace -- --all-targets --locked
cargo deny check
```

`#[sqlx::test]` creates an isolated database per test and applies `migrations/`;
tests never mock SQL. CI (`.github/workflows/ci.yml`) runs formatting, check,
clippy, tests against PostgreSQL, the MSRV build, an online SQLx cache check,
`cargo-deny`, and a Docker image build.

## Changing SQL

```bash
sqlx migrate add <description>
DATABASE_URL=postgres://postgres:postgres@localhost:5432/starter \
  SQLX_OFFLINE=false cargo sqlx migrate run
DATABASE_URL=postgres://postgres:postgres@localhost:5432/starter \
  SQLX_OFFLINE=false cargo sqlx prepare --workspace -- --all-targets
```

Commit both `migrations/` and the regenerated `.sqlx/` directory. Run
`cargo sqlx prepare --check --workspace -- --all-targets` in CI to catch stale
metadata.

## Adding another bounded context

1. Create `crates/domain-<name>` with value objects, entities, events, and ports.
   Keep it free of `axum`, `sqlx`, and HTTP clients.
2. Add concrete query functions in `infra-postgres` that take `&mut PgConnection`
   (writes) or `&PgPool` (reads), plus a migration.
3. Implement external ports in `infra-external`.
4. Add DTOs, `TryFrom` validation, handlers with `utoipa::path`, router entries,
   and OpenAPI components in `api-server`; wire adapters in `main`.

## License

MIT — see [`LICENSE`](LICENSE). Workspace crates are marked `publish = false`
because the repository is distributed as a whole rather than as individual
crates.
