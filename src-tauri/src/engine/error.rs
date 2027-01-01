// error.rs - structured backend errors crossing the IPC boundary.
//
// Every command failure eventually travels as { code, detail }: `code` is the
// machine key the UI maps to copy, `detail` is optional technical context for
// logs and the unknown-error fallback. Commands migrate domain by domain;
// unmigrated Result<T, String> errors still reach the UI as plain strings and
// the frontend normalizer accepts both shapes.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AppError {
    pub code: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: None,
        }
    }

    pub fn with_detail(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: Some(detail.into()),
        }
    }

    /// Wrap a legacy engine string without changing what the UI sees.
    /// The exact text stays in `code` so the TS normalizer reproduces it
    /// verbatim (and the exact "cancelled" sentinel keeps its behavior).
    pub fn legacy(raw: impl Into<String>) -> Self {
        Self {
            code: raw.into(),
            detail: None,
        }
    }

    pub fn cancelled() -> Self {
        Self::new("cancelled")
    }

    pub fn is_cancelled(&self) -> bool {
        self.code == "cancelled"
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "{}: {}", self.code, detail),
            None => f.write_str(&self.code),
        }
    }
}

impl From<String> for AppError {
    fn from(raw: String) -> Self {
        Self::legacy(raw)
    }
}

impl From<&str> for AppError {
    fn from(raw: &str) -> Self {
        Self::legacy(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_code_and_detail() {
        let err =
            AppError::with_detail("SETTINGS_WRITE_FAILED", "cannot commit settings: disk full");
        assert_eq!(
            serde_json::to_value(&err).unwrap(),
            serde_json::json!({
                "code": "SETTINGS_WRITE_FAILED",
                "detail": "cannot commit settings: disk full"
            })
        );
    }

    #[test]
    fn absent_detail_serializes_as_null() {
        let err = AppError::new("SESSION_ALREADY_RUNNING");
        assert_eq!(
            serde_json::to_value(&err).unwrap(),
            serde_json::json!({"code": "SESSION_ALREADY_RUNNING", "detail": null})
        );
    }

    #[test]
    fn display_joins_code_and_detail() {
        assert_eq!(
            AppError::with_detail("PF_WRITE_FAILED", "access denied").to_string(),
            "PF_WRITE_FAILED: access denied"
        );
        assert_eq!(
            AppError::new("PF_WRITE_FAILED").to_string(),
            "PF_WRITE_FAILED"
        );
    }

    #[test]
    fn legacy_strings_round_trip_verbatim() {
        let err = AppError::from("GAMELOOP_DETECTION_FAILED: tasklist unavailable".to_string());
        assert_eq!(err.code, "GAMELOOP_DETECTION_FAILED: tasklist unavailable");
        assert_eq!(err.detail, None);
        assert_eq!(
            err.to_string(),
            "GAMELOOP_DETECTION_FAILED: tasklist unavailable"
        );
        // the exact sentinel survives the legacy conversion
        assert!(AppError::from("cancelled").is_cancelled());
    }

    #[test]
    fn cancelled_is_recognized_by_code() {
        assert!(AppError::cancelled().is_cancelled());
        assert_eq!(AppError::cancelled().to_string(), "cancelled");
        assert!(!AppError::new("TWEAK_WRITE_FAILED").is_cancelled());
    }
}
