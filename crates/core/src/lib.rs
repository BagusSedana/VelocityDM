//! VelocityDM core download engine — zero UI dependency.

pub mod engine;
pub mod error;
pub mod events;
pub mod file_writer;
pub mod instagram_grid;
pub mod models;
pub mod packs;
pub mod platform;
pub mod security;
pub mod services;
pub mod speed_limiter;
pub mod storage;
pub mod transport;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
