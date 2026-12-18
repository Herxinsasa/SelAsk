//! @brief Shared application error types serialized across the Tauri IPC boundary.

use std::fmt;

use serde::{Deserialize, Serialize};

/// @brief Machine-readable error codes shared with the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ConfigInvalid,
    KeyDecryptFailed,
    ProfileNotFound,
    LlmUnauthorized,
    LlmRateLimited,
    LlmTimeout,
    LlmNetwork,
    LlmUpstream,
    LlmCancelled,
    ArchiveIoError,
    ArchiveFileMissing,
    PetInvalidPack,
    PetNotFound,
    SystemError,
}

/// @brief Unified error payload returned by backend operations and IPC commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

impl AppError {
    /// @brief Create an error without technical detail.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    /// @brief Create an error with optional diagnostic detail (must never contain secrets).
    pub fn with_detail(
        code: ErrorCode,
        message: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            detail: Some(detail.into()),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "[{:?}] {}: {}", self.code, self.message, detail),
            None => write!(f, "[{:?}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for AppError {}
