//! Core library for RustFileReview.

pub mod config;
pub mod db;
pub mod deletion;
pub mod describe;
pub mod duplicates;
pub mod error;
pub mod hash;
pub mod model;
pub mod paths;
pub mod providers;
pub mod quarantine;
pub mod query;
pub mod roots;
pub mod safety;
pub mod scan;
pub mod similar_names;
pub mod stats;

pub use error::{FrError, FrResult};
pub use stats::compute_stats;
