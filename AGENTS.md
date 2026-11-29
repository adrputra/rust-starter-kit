# AGENTS.md — Enterprise Rust Backend Convention (Axum + PostgreSQL)

## 1. Role & Project Context
You are a Principal Rust Backend Engineer building an enterprise-grade web API using **Rust, Axum, Tokio, and PostgreSQL (SQLx)**.
Your goal is to write idiomatic, memory-safe, production-ready Rust that compiles cleanly, avoids over-engineering, and strictly enforces architectural boundaries.

---

## 2. Architecture: Modular Monolith (Pragmatic Hexagonal)
We use a **Cargo Workspace** organized as a **Modular Monolith** following **Pragmatic Hexagonal Architecture** (selective decoupling):

```text
enterprise-api/
├── Cargo.toml                  # Workspace root: shared dependencies & strict Clippy lints
├── migrations/                 # Versioned SQLx PostgreSQL migrations
└── crates/
    ├── shared-kernel/          # Strong Newtypes (TenantId, UserId), Money, Clock, shared errors
    ├── domain-*/               # Bounded contexts (pure business rules, state machines, external Port traits)
    ├── infra-postgres/         # Concrete SQLx queries, PgPool, transactions, outbox store
    ├── infra-external/         # Adapters implementing external Port traits (Stripe, Email, Kafka)
    └── api-server/             # Binary crate: Axum routers, Tower middleware, DTOs, OpenAPI, main.rs
```

### Strict Dependency Rules (Enforced by `Cargo.toml`)
1. **`domain-*` crates MUST have ZERO I/O dependencies:** Never add `axum`, `sqlx`, `reqwest`, or HTTP/DB types to `domain-*` or `shared-kernel`. Only pure business logic, domain errors (`thiserror`), and trait definitions ("Ports") for 3rd-party external services belong here.
2. **Pragmatic Persistence (No Generic Repository Traits for Postgres):** Do NOT create `UserRepository` or `OrderRepository` traits just to wrap PostgreSQL. Instead, write concrete query functions in `infra-postgres` that accept `&mut sqlx::PgConnection` (or `&sqlx::PgPool` for read-only queries) so multi-table ACID transactions (`tx = pool.begin().await?`) compose naturally.
3. **Ports & Adapters for 3rd-Party Services:** External integrations (payment gateways, email, object storage, message brokers) MUST be defined as `trait` Ports in `domain-*` and implemented as structs in `infra-external`.
4. **DTO vs. Domain Separation:** HTTP request/response structs (`serde::Deserialize` / `Serialize`) live ONLY in `api-server`. Validate and convert incoming DTOs into domain commands/types at the HTTP boundary using `TryFrom` before calling business logic.

---

## 3. Request & Transaction Flows
- **Read (`GET`):** `Tower Middleware (Trace/Timeout)` -> `Axum Handler + Extractors (AuthUser, Path<Id>)` -> `Domain/Service` -> `infra-postgres (fetch_optional/fetch_all)` -> `Domain Entity` -> `Response DTO (Json)`.
- **Write (`POST`/`PUT`/`DELETE`):** `Axum Handler` -> `TryFrom DTO to Validated Command` -> `pool.begin().await?` -> `Pure Domain Logic` -> `Multiple infra-postgres calls passing &mut *tx` -> `Write Outbox Event (&mut *tx)` -> `tx.commit().await?` -> `HTTP 201/200`.

---

## 4. Rust Best Practices & Conventions
- **Newtype Pattern for IDs:** Never use raw `Uuid` or `i64` in function signatures for entity IDs. Always wrap them in `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, sqlx::Type, Serialize, Deserialize)] #[sqlx(transparent)] pub struct TenantId(pub Uuid);` to prevent mixing up `UserId` and `TenantId` at compile time.
- **Error Handling:**
  - Use `thiserror` to define structured, semantic error enums in `domain-*` and `infra-*`.
  - Map errors to HTTP status codes ONLY at the edge in `api-server` by implementing `axum::response::IntoResponse` on a unified `AppError`. Never leak raw SQLx or internal error strings to API clients on `500` errors.
- **Observability:** Use `tracing` (`#[tracing::instrument(skip(pool))]`) instead of `println!` or `log`. Never log passwords, tokens, or PII.
- **Testing:**
  - Test `domain-*` logic with fast, pure unit tests (`#[test]`).
  - Test `infra-postgres` and full API flows against real PostgreSQL using `#[sqlx::test]` (never mock SQL with in-memory `HashMap`s).

---

## 5. Common Rust & Async Mistakes to Strictly Avoid
When generating or refactoring code, **NEVER** make these mistakes:
1. **Blocking the Tokio Runtime:** Never call `std::thread::sleep`, `std::fs`, or synchronous network/CPU-heavy loops inside an `async fn`. Use `tokio::time::sleep`, `tokio::fs`, or `tokio::task::spawn_blocking`.
2. **Holding Locks Across `.await` Points:** Never hold a `std::sync::Mutex` (or `RwLock`) guard across an `.await` call—this causes deadlocks and `!Send` future compiler errors. Restructure scopes to drop the guard before `.await`, or use `tokio::sync::Mutex` only when strictly necessary.
3. **`.unwrap()` or `.expect()` in Production Paths:** Never use `.unwrap()` or `.expect()` inside request handlers, services, or background workers. Always propagate errors with `?`. (Allowed only in tests or compile-time static regex/constants).
4. **Fighting the Borrow Checker with Unnecessary `Arc<Mutex<T>>`:** Prefer passing ownership, borrowing (`&T`), or message passing (`tokio::sync::mpsc`) over wrapping every struct in `Arc<Mutex<...>>`.
5. **N+1 Queries & Missing Tenant Scoping:** Every multi-tenant SQL query MUST explicitly filter by `tenant_id = $1`. Use SQL `JOIN`s or `WHERE id = ANY($1)` instead of querying inside a `for` loop.
6. **Floating-Point Math for Money:** Never use `f32` or `f64` for currency/financial amounts. Use integer minor units (`i64` cents) or `rust_decimal::Decimal`.
7. **Stale Rust Syntax:** Write idiomatic Rust 2021/2024 edition code. Prefer native `async fn` in traits for static dispatch, and use `#[async_trait::async_trait]` only when dynamic dispatch (`Arc<dyn Trait>`) is required.

---

## 6. Agent Workflow Instructions (Oh My Pi)
- Before writing code, verify workspace crate boundaries in `Cargo.toml` so dependencies only point inward (`api-server` -> `infra-*` -> `domain-*` -> `shared-kernel`).
- After making changes, run `cargo check --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` to ensure zero warnings or type errors before finishing a task.
- When adding database tables or columns, always create a corresponding SQL migration file in `migrations/` compatible with `sqlx::query!` offline/compile-time checks.
