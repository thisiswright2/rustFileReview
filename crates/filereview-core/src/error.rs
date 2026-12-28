use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FrError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),

    #[error("path error: {0}")]
    Path(String),

    #[error("safety violation: {0}")]
    Safety(String),

    #[error("db error: {0}")]
    Db(String),

    #[error("invalid input: {0}")]
    Invalid(String),

    #[error("not found: {0}")]
    NotFound(String),
}

pub type FrResult<T> = Result<T, FrError>;
