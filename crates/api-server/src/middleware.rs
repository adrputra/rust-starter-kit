use std::time::Instant;

use axum::{
    Json,
    body::Body,
    http::{HeaderValue, Method, Request, StatusCode, header::CONTENT_TYPE},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::error::{ErrorBody, ErrorResponse};

/// Records request count and latency. Labels intentionally avoid raw paths so
/// `/v1/users/{id}` cannot explode metric cardinality.
pub async fn track_metrics(request: Request<Body>, next: Next) -> Response {
    let method = request.method().clone();
    let started = Instant::now();
    let response = next.run(request).await;
    let status = response.status().as_u16().to_string();

    metrics::counter!(
        "http_requests_total",
        "method" => method.to_string(),
        "status" => status.clone()
    )
    .increment(1);
    metrics::histogram!(
        "http_request_duration_seconds",
        "method" => method.to_string(),
        "status" => status
    )
    .record(started.elapsed().as_secs_f64());

    response
}

/// Normalizes framework-generated rejections (body limit, malformed JSON,
/// unmatched routes, timeouts) into the same JSON error contract as `AppError`.
pub async fn normalize_errors(request: Request<Body>, next: Next) -> Response {
    let is_head = request.method() == Method::HEAD;
    let response = next.run(request).await;

    if !response.status().is_client_error() && !response.status().is_server_error() {
        return response;
    }

    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if is_json || is_head {
        return response;
    }

    let status = response.status();
    let (code, message) = match status {
        StatusCode::BAD_REQUEST => ("invalid_request", "request body is not valid JSON"),
        StatusCode::UNAUTHORIZED => ("unauthorized", "authentication is required"),
        StatusCode::NOT_FOUND => ("not_found", "resource not found"),
        StatusCode::METHOD_NOT_ALLOWED => (
            "method_not_allowed",
            "method is not allowed for this resource",
        ),
        StatusCode::REQUEST_TIMEOUT => ("request_timeout", "request timed out"),
        StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "request body is too large"),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => {
            ("unsupported_media_type", "content type is not supported")
        }
        status if status.is_server_error() => {
            tracing::error!(%status, "framework error response");
            ("internal_error", "internal server error")
        }
        _ => ("request_failed", "request failed"),
    };

    let (mut parts, _body) = response.into_parts();
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    parts
        .headers
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    parts.status = status;

    let (_, json_body) = Json(ErrorResponse {
        error: ErrorBody {
            code: code.to_owned(),
            message: message.to_owned(),
        },
    })
    .into_response()
    .into_parts();

    Response::from_parts(parts, json_body)
}
