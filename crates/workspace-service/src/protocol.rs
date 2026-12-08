use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL: u32 = 1;
pub const MAX_FRAME: usize = 2 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    pub pipe: String,
    pub principal_id: String,
    pub secret: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub protocol: u32,
    pub principal_id: String,
    pub secret: String,
    pub request: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServiceError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub detail: Value,
}

impl ServiceError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail: Value::Null,
        }
    }
    pub fn value(&self) -> Value {
        json!({"code":self.code,"message":self.message,"detail":self.detail})
    }
}
impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ServiceError {}
impl From<plan_core::Error> for ServiceError {
    fn from(error: plan_core::Error) -> Self {
        Self {
            code: error.code().into(),
            message: error.to_string(),
            detail: error.payload(),
        }
    }
}
impl From<std::io::Error> for ServiceError {
    fn from(error: std::io::Error) -> Self {
        Self::new("SERVICE_IO", error.to_string())
    }
}
impl From<rusqlite::Error> for ServiceError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new("SERVICE_DATABASE", error.to_string())
    }
}
impl From<serde_json::Error> for ServiceError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("INVALID_REQUEST", error.to_string())
    }
}
pub type ServiceResult<T> = Result<T, ServiceError>;

pub fn parse<T: serde::de::DeserializeOwned>(value: Value) -> ServiceResult<T> {
    serde_json::from_value(value).map_err(Into::into)
}
