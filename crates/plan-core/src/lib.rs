pub mod chunking;
pub mod embedding;
pub mod search;
pub mod storage;

use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("project scope denied")]
    ScopeDenied,
    #[error("operation is outside this connection's allowed scope: {operation}")]
    OperationDenied { operation: String },
    #[error("this connection is read-only")]
    ReadOnly,
    #[error("accepted content requires the local review workflow")]
    ReviewRequired,
    #[error("document not found")]
    NotFound,
    #[error("revision conflict: expected {expected}, current {current}")]
    RevisionConflict { expected: i64, current: i64 },
    #[error("project sequence conflict: expected {expected}, current {current}; refresh bootstrap/context and retry")]
    SequenceConflict { expected: i64, current: i64 },
    #[error("invalid task transition: {0}")]
    InvalidTransition(String),
    #[error("task dependencies are not completed at their current document revisions")]
    DependencyNotReady,
    #[error(
        "this operation requires a newer schema; open the project with write access once to migrate"
    )]
    MigrationRequired,
    #[error("idempotency key was already used with a different request")]
    IdempotencyConflict,
    #[error("project writes are paused")]
    WritesPaused,
    #[error("operation approval was invalidated; prepare a new operation")]
    ApprovalInvalidated,
    #[error("operation requires local approval: {intent_id}")]
    ApprovalRequired { intent_id: String },
    #[error("operation approval has expired")]
    ApprovalExpired,
    #[error("content integrity error: {0}")]
    Integrity(String),
    #[error("unsupported storage format: {0}")]
    UnsupportedFormat(i64),
    #[error("embedding model or generation mismatch")]
    ModelMismatch,
    #[error("cloud embedding is disabled for this project")]
    ModelPolicyDenied,
    #[error("embedding service unavailable: {0}")]
    ModelUnavailable(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "INVALID_INPUT",
            Self::ScopeDenied => "PROJECT_SCOPE_DENIED",
            Self::OperationDenied { .. } => "OPERATION_SCOPE_DENIED",
            Self::ReadOnly => "READ_ONLY",
            Self::ReviewRequired => "REVIEW_REQUIRED",
            Self::NotFound => "NOT_FOUND",
            Self::RevisionConflict { .. } => "REVISION_CONFLICT",
            Self::SequenceConflict { .. } => "SEQUENCE_CONFLICT",
            Self::InvalidTransition(_) => "INVALID_TRANSITION",
            Self::DependencyNotReady => "DEPENDENCY_NOT_READY",
            Self::MigrationRequired => "MIGRATION_REQUIRED",
            Self::IdempotencyConflict => "IDEMPOTENCY_CONFLICT",
            Self::WritesPaused => "WRITES_PAUSED",
            Self::ApprovalInvalidated => "APPROVAL_INVALIDATED",
            Self::ApprovalRequired { .. } => "APPROVAL_REQUIRED",
            Self::ApprovalExpired => "APPROVAL_EXPIRED",
            Self::Integrity(_) => "CONTENT_INTEGRITY_ERROR",
            Self::UnsupportedFormat(_) => "UNSUPPORTED_FORMAT",
            Self::ModelMismatch => "MODEL_MISMATCH",
            Self::ModelPolicyDenied => "MODEL_POLICY_DENIED",
            Self::ModelUnavailable(_) => "MODEL_UNAVAILABLE",
            Self::Io(_) => "IO_ERROR",
            Self::Database(_) => "DATABASE_ERROR",
            Self::Json(_) => "INVALID_JSON",
        }
    }

    pub fn payload(&self) -> serde_json::Value {
        let mut value = serde_json::json!({"code": self.code(), "message": self.to_string()});
        if let Self::OperationDenied { operation } = self {
            value["operation"] = operation.clone().into();
        }
        if let Self::ApprovalRequired { intent_id } = self {
            value["intent_id"] = intent_id.clone().into();
        }
        if let Self::RevisionConflict { expected, current } = self {
            value["expected_revision"] = (*expected).into();
            value["current_revision"] = (*current).into();
        }
        if let Self::SequenceConflict { expected, current } = self {
            value["expected_sequence"] = (*expected).into();
            value["current_sequence"] = (*current).into();
        }
        value
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    DraftWrite,
    LocalReview,
}

#[derive(Debug, Clone, Serialize)]
pub struct Citation {
    pub project_id: String,
    pub document_id: String,
    pub revision: i64,
    pub content_hash: String,
    pub uri: String,
}
