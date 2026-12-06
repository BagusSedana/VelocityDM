//! VelocityDM core download engine — zero UI dependency.

pub mod error;
pub mod events;
pub mod file_writer;
pub mod models;
pub mod services;
pub mod storage;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
