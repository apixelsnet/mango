use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::fmt;

pub type Result<T> = std::result::Result<T, AppError>;

/// An error as the API reports it: `{"error": {"code", "message"}}`.
#[derive(Debug)]
pub struct AppError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    /// Seconds a site asked to be left alone for, when a source failed by that and the site said.
    pub retry_after: Option<u64>,
    /// The source whose web view may help: its site checks who asks, or wants a sign-in.
    pub web_view: Option<i64>,
}

impl AppError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            code: code.to_owned(),
            message: message.into(),
            retry_after: None,
            web_view: None,
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "bad_request", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(500, "internal", message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for AppError {}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // 500 is a bug here. 502 to 504 are a store, a source or the host misbehaving.
        if self.status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!("{self}");
        } else if self.status.is_server_error() {
            tracing::warn!("{self}");
        }
        let mut body = json!({ "error": { "code": self.code, "message": self.message } });
        if let Some(source) = self.web_view {
            body["error"]["webView"] = source.to_string().into();
        }
        // A proxy in front of Mango (Cloudflare's, for one) shows its own page in place of a
        // 502 or 504, so the reason never reaches the reader. Both go out as 503, which such
        // proxies pass on as it is.
        let status = match self.status {
            StatusCode::BAD_GATEWAY | StatusCode::GATEWAY_TIMEOUT => StatusCode::SERVICE_UNAVAILABLE,
            status => status,
        };
        (status, Json(body)).into_response()
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal(format!("database: {e}"))
    }
}

impl From<zip::result::ZipError> for AppError {
    fn from(e: zip::result::ZipError) -> Self {
        Self::internal(format!("archive: {e}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::internal(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_errors_go_out_as_503() {
        let status = |code| AppError::new(code, "x", "y").into_response().status().as_u16();
        assert_eq!(status(502), 503);
        assert_eq!(status(504), 503);
        assert_eq!(status(503), 503);
        assert_eq!(status(404), 404);
        assert_eq!(status(500), 500);
    }
}
