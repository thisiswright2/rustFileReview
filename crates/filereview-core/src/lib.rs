//! Core library for RustFileReview.

pub mod db;
pub mod error;
pub mod paths;
pub mod safety;

pub use error::{FrError, FrResult};
