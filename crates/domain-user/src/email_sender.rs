use async_trait::async_trait;
use thiserror::Error;

use crate::Email;

/// A message for the [`EmailSender`] port, independent of any provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    to: Email,
    subject: String,
    body: String,
}

impl EmailMessage {
    #[must_use]
    pub fn new(to: Email, subject: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            to,
            subject: subject.into(),
            body: body.into(),
        }
    }

    #[must_use]
    pub const fn to(&self) -> &Email {
        &self.to
    }

    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }
}

#[derive(Debug, Error)]
pub enum EmailSenderError {
    #[error("recipient address is invalid")]
    InvalidRecipient,
    #[error("sender address is invalid")]
    InvalidSender,
    #[error("message is malformed: {0}")]
    InvalidMessage(String),
    #[error("smtp transport failed: {0}")]
    Transport(String),
}

impl EmailSenderError {
    /// `true` when retrying the same message cannot succeed.
    #[must_use]
    pub const fn is_permanent(&self) -> bool {
        !matches!(self, Self::Transport(_))
    }
}

/// Port implemented by external email providers.
///
/// Dynamic dispatch is used because the API wires one adapter from
/// configuration into a background worker.
#[async_trait]
pub trait EmailSender: Send + Sync {
    async fn send(&self, message: &EmailMessage) -> Result<(), EmailSenderError>;
}
