use std::{future::pending, sync::Arc};

use anyhow::Context;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    api_server::config::load_dotenv()?;
    init_tracing()?;

    let config = api_server::config::Config::from_env().context("invalid configuration")?;

    let pool = infra_postgres::connect(&config.database_url, config.db_max_connections)
        .await
        .context("failed to connect to PostgreSQL")?;
    infra_postgres::run_migrations(&pool)
        .await
        .context("failed to apply migrations")?;

    let email_sender: Arc<dyn domain_user::EmailSender> = Arc::new(
        infra_external::SmtpEmailSender::new(&config.smtp).context("failed to configure SMTP")?,
    );

    let metrics_handle = metrics_exporter_prometheus::PrometheusBuilder::new()
        .install_recorder()
        .context("failed to install Prometheus recorder")?;

    let state = api_server::AppState {
        pool: pool.clone(),
        jwt: api_server::auth::JwtValidator::new(
            config.jwt_secret.clone(),
            config.jwt_issuer.clone(),
            config.jwt_audience.clone(),
            config.jwt_leeway_seconds,
        ),
        clock: Arc::new(shared_kernel::SystemClock),
        metrics: Some(Arc::new(metrics_handle)),
    };

    let shutdown = CancellationToken::new();
    let worker = tokio::spawn(api_server::worker::run(
        pool,
        email_sender,
        api_server::worker::WorkerConfig {
            worker_id: config.outbox_worker_id.clone(),
            poll_interval: config.outbox_poll_interval,
            max_attempts: config.outbox_max_attempts,
        },
        shutdown.clone(),
    ));

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .context("failed to bind HTTP listener")?;
    let address = listener
        .local_addr()
        .context("failed to read listener address")?;
    tracing::info!(%address, "api listening");

    let server_shutdown = shutdown.clone();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, api_server::router::build(state))
            .with_graceful_shutdown(async move { server_shutdown.cancelled().await })
            .await
    });

    tokio::select! {
        result = &mut server => {
            result.context("HTTP server task panicked")?.context("HTTP server failed")?;
        }
        () = shutdown_signal() => {
            shutdown.cancel();
            match tokio::time::timeout(config.shutdown_timeout, &mut server).await {
                Ok(result) => {
                    result.context("HTTP server task panicked")?.context("HTTP server failed")?;
                }
                Err(_) => {
                    tracing::warn!("HTTP drain exceeded SHUTDOWN_TIMEOUT_SECONDS; aborting");
                    server.abort();
                }
            }
        }
    }

    shutdown.cancel();
    match tokio::time::timeout(config.shutdown_timeout, worker).await {
        Ok(result) => result.context("outbox worker panicked")?,
        Err(_) => tracing::warn!("outbox worker did not stop before the shutdown timeout"),
    }

    Ok(())
}

fn init_tracing() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info"));
    let json = std::env::var("LOG_FORMAT").is_ok_and(|value| value.eq_ignore_ascii_case("json"));

    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if json {
        builder
            .json()
            .try_init()
            .map_err(|error| anyhow::anyhow!("failed to install tracing subscriber: {error}"))
    } else {
        builder
            .try_init()
            .map_err(|error| anyhow::anyhow!("failed to install tracing subscriber: {error}"))
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        match tokio::signal::ctrl_c().await {
            Ok(()) => {}
            Err(error) => {
                tracing::error!(%error, "failed to listen for ctrl-c");
                pending::<()>().await;
            }
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "failed to listen for SIGTERM");
                pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }

    tracing::info!("shutdown signal received");
}
