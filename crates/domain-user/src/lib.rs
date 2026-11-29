//! User bounded context.
//!
//! This crate is pure: business rules, value objects, domain events, and the
//! external [`EmailSender`] port. It knows nothing about Axum, SQLx, or SMTP.

mod display_name;
mod email;
mod email_sender;
mod error;
mod event;
mod user;

pub use display_name::DisplayName;
pub use email::Email;
pub use email_sender::{EmailMessage, EmailSender, EmailSenderError};
pub use error::UserError;
pub use event::UserRegistered;
pub use user::User;
