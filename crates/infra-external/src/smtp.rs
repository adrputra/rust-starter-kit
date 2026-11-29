use std::{fmt, str::FromStr, time::Duration};

use async_trait::async_trait;
use domain_user::{EmailMessage, EmailSender, EmailSenderError};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::Mailbox,
    transport::smtp::authentication::Credentials,
};
use thiserror::Error;

/// Connection settings for the SMTP adapter.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub timeout_seconds: u64,
}

impl fmt::Debug for SmtpConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("from", &self.from)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum SmtpError {
    #[error("SMTP sender address is invalid")]
    InvalidSender,
    #[error("SMTP username and password must be configured together")]
    IncompleteCredentials,
    #[error("SMTP transport setup failed: {0}")]
    Transport(#[source] lettre::transport::smtp::Error),
}

/// SMTP implementation of the domain [`EmailSender`] port.
pub struct SmtpEmailSender {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpEmailSender {
    /// Builds the adapter. `tls = false` is intended for a local mail sink such
    /// as Mailpit; production deployments use implicit TLS on port 465.
    pub fn new(config: &SmtpConfig) -> Result<Self, SmtpError> {
        let from = Mailbox::from_str(&config.from).map_err(|_| SmtpError::InvalidSender)?;

        let builder = if config.tls {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)
                .map_err(SmtpError::Transport)?
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host)
        };

        let builder = builder
            .port(config.port)
            .timeout(Some(Duration::from_secs(config.timeout_seconds)));
        let builder = match (&config.username, &config.password) {
            (Some(username), Some(password)) => {
                builder.credentials(Credentials::new(username.clone(), password.clone()))
            }
            (None, None) => builder,
            _ => return Err(SmtpError::IncompleteCredentials),
        };

        Ok(Self {
            transport: builder.build(),
            from,
        })
    }
}

#[async_trait]
impl EmailSender for SmtpEmailSender {
    async fn send(&self, message: &EmailMessage) -> Result<(), EmailSenderError> {
        let recipient = Mailbox::from_str(message.to().as_str())
            .map_err(|_| EmailSenderError::InvalidRecipient)?;

        let email = Message::builder()
            .from(self.from.clone())
            .to(recipient)
            .subject(message.subject())
            .body(message.body().to_owned())
            .map_err(|error| EmailSenderError::InvalidMessage(error.to_string()))?;

        self.transport
            .send(email)
            .await
            .map_err(|error| EmailSenderError::Transport(error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SmtpConfig {
        SmtpConfig {
            host: "localhost".to_owned(),
            port: 1025,
            tls: false,
            username: None,
            password: None,
            from: "no-reply@example.com".to_owned(),
            timeout_seconds: 15,
        }
    }

    #[test]
    fn rejects_incomplete_credentials() {
        let mut config = config();
        config.username = Some("user".to_owned());

        assert!(matches!(
            SmtpEmailSender::new(&config),
            Err(SmtpError::IncompleteCredentials)
        ));
    }

    #[test]
    fn rejects_invalid_sender() {
        let mut config = config();
        config.from = "not-an-address".to_owned();

        assert!(matches!(
            SmtpEmailSender::new(&config),
            Err(SmtpError::InvalidSender)
        ));
    }

    #[test]
    fn debug_redacts_password() {
        let mut config = config();
        config.username = Some("user".to_owned());
        config.password = Some("super-secret".to_owned());

        let rendered = format!("{config:?}");

        assert!(!rendered.contains("super-secret"));
        assert!(rendered.contains("***"));
    }
}
