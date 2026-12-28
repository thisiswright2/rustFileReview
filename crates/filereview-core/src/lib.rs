//! Core library for RustFileReview.

pub mod db;
pub mod error;
pub mod hash;
pub mod model;
pub mod paths;
pub mod roots;
pub mod safety;
pub mod scan;

pub use error::{FrError, FrResult};
