//! Adapters for third-party services.

mod smtp;

pub use smtp::{SmtpConfig, SmtpEmailSender, SmtpError};
