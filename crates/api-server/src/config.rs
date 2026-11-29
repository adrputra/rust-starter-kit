use std::{env, fmt::Display, net::SocketAddr, str::FromStr, time::Duration};

use infra_external::SmtpConfig;
use thiserror::Error;

/// Process configuration, validated once at startup.
#[derive(Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub db_max_connections: u32,
    pub jwt_secret: String,
    pub jwt_issuer: String,
    pub jwt_audience: String,
    pub jwt_leeway_seconds: u64,
    pub smtp: SmtpConfig,
    pub outbox_worker_id: String,
    pub outbox_poll_interval: Duration,
    pub outbox_max_attempts: i32,
    pub shutdown_timeout: Duration,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url = required("DATABASE_URL")?;

        let jwt_secret = required("JWT_SECRET")?;
        if jwt_secret.len() < 32 {
            return Err(ConfigError::Invalid {
                name: "JWT_SECRET",
                reason: "must be at least 32 bytes".to_owned(),
            });
        }

        let jwt_issuer = required("JWT_ISSUER")?;
        let jwt_audience = required("JWT_AUDIENCE")?;
        let jwt_leeway_seconds = optional_parse("JWT_LEEWAY_SECONDS", 30_u64)?;

        let username = optional("SMTP_USERNAME");
        let password = optional("SMTP_PASSWORD");
        if username.is_some() != password.is_some() {
            return Err(ConfigError::Invalid {
                name: "SMTP_USERNAME/SMTP_PASSWORD",
                reason: "must be set together".to_owned(),
            });
        }

        let db_max_connections = optional_parse("DB_MAX_CONNECTIONS", 10_u32)?;
        if db_max_connections == 0 {
            return Err(ConfigError::Invalid {
                name: "DB_MAX_CONNECTIONS",
                reason: "must be greater than zero".to_owned(),
            });
        }

        let outbox_max_attempts = optional_parse("OUTBOX_MAX_ATTEMPTS", 10_i32)?;
        if outbox_max_attempts < 1 {
            return Err(ConfigError::Invalid {
                name: "OUTBOX_MAX_ATTEMPTS",
                reason: "must be at least 1".to_owned(),
            });
        }

        Ok(Self {
            bind_addr: optional_parse("BIND_ADDR", SocketAddr::from(([0, 0, 0, 0], 3000)))?,
            database_url,
            db_max_connections,
            jwt_secret,
            jwt_issuer,
            jwt_audience,
            jwt_leeway_seconds,
            smtp: SmtpConfig {
                host: required("SMTP_HOST")?,
                port: optional_parse("SMTP_PORT", 1025_u16)?,
                tls: optional_parse("SMTP_TLS", false)?,
                username,
                password,
                from: required("SMTP_FROM")?,
                timeout_seconds: optional_parse("SMTP_TIMEOUT_SECONDS", 15_u64)?,
            },
            outbox_worker_id: optional("OUTBOX_WORKER_ID")
                .unwrap_or_else(|| format!("api-{}", std::process::id())),
            outbox_poll_interval: Duration::from_millis(optional_parse(
                "OUTBOX_POLL_INTERVAL_MS",
                1_000_u64,
            )?),
            outbox_max_attempts,
            shutdown_timeout: Duration::from_secs(optional_parse(
                "SHUTDOWN_TIMEOUT_SECONDS",
                30_u64,
            )?),
        })
    }
}

fn required(key: &'static str) -> Result<String, ConfigError> {
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => Ok(value),
        Ok(_) | Err(env::VarError::NotPresent) => Err(ConfigError::Missing(key)),
        Err(env::VarError::NotUnicode(_)) => Err(ConfigError::Invalid {
            name: key,
            reason: "value is not valid unicode".to_owned(),
        }),
    }
}

fn optional(key: &'static str) -> Option<String> {
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => Some(value),
        Ok(_) | Err(_) => None,
    }
}

fn optional_parse<T>(key: &'static str, default: T) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: Display,
{
    match optional(key) {
        Some(raw) => raw.parse::<T>().map_err(|error| ConfigError::Invalid {
            name: key,
            reason: error.to_string(),
        }),
        None => Ok(default),
    }
}

/// Loads `.env` when present. A malformed file is an error, not a silent no-op.
pub fn load_dotenv() -> anyhow::Result<()> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(anyhow::Error::new(error).context("failed to load .env")),
    }
}
