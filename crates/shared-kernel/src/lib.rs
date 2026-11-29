//! Pure building blocks shared by every bounded context.
//!
//! This crate intentionally has no I/O dependencies: no HTTP, database, or
//! third-party service clients. Database encoding lives in `infra-postgres`
//! because Rust's orphan rules do not allow `sqlx` trait impls for types owned
//! by this crate.

pub mod clock;
pub mod ids;
pub mod money;

pub use clock::{Clock, SystemClock};
pub use ids::{TenantId, UserId};
pub use money::{Currency, Money, MoneyError};
