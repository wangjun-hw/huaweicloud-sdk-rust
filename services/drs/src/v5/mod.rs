#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]
pub mod model;
mod client;
pub use client::*;
mod region;
pub use region::*;
pub use model::*;
