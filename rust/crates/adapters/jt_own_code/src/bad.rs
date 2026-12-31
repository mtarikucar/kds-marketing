//! Why something was not done, in words its reader can act on.

use jt_app::error::AppError;
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The code, or what was asked, breaks a rule.
    Refused,
    Missing,
    Forbidden,
    /// It clashes with what is there now.
    Clash,
    /// Something failed on our side.
    Broken,
}

#[derive(Clone, Debug)]
pub struct Bad {
    pub kind: Kind,
    pub message: String,
}
pub type Res<T> = Result<T, Bad>;

impl Bad {
    pub fn new(kind: Kind, message: impl Into<String>) -> Bad {
        Bad {
            kind,
            message: message.into(),
        }
    }
}
impl From<String> for Bad {
    fn from(message: String) -> Bad {
        Bad::new(Kind::Refused, message)
    }
}
impl From<&str> for Bad {
    fn from(message: &str) -> Bad {
        message.to_owned().into()
    }
}
impl std::fmt::Display for Bad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<Bad> for AppError {
    fn from(e: Bad) -> AppError {
        let details = json!({ "own_code": true });
        match e.kind {
            Kind::Refused => AppError::validation(e.message, details),
            Kind::Missing => AppError::not_found_with(e.message, details),
            Kind::Forbidden => AppError::forbidden_with(e.message, details),
            Kind::Clash => AppError::conflict_with(e.message, details),
            Kind::Broken => {
                tracing::error!(
                    tags.module = jt_app::gate::OWN_CODE,
                    error = e.message,
                    "a business's own modules could not be kept"
                );
                AppError::internal("the workspace's own modules cannot be read or kept now")
            }
        }
    }
}
