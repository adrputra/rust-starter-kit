//! HTTP edge: extractors, DTOs, error mapping, routing, and background wiring.

pub mod auth;
pub mod config;
pub mod dto;
pub mod error;
pub mod handlers;
pub mod middleware;
pub mod openapi;
pub mod router;
pub mod state;
pub mod worker;

pub use state::AppState;
