use std::sync::Arc;

use metrics_exporter_prometheus::PrometheusHandle;
use shared_kernel::Clock;
use sqlx::PgPool;

use crate::auth::JwtValidator;

/// Shared handler state. Everything here is cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt: JwtValidator,
    pub clock: Arc<dyn Clock>,
    /// Present in the binary; tests construct state without a global recorder.
    pub metrics: Option<Arc<PrometheusHandle>>,
}
