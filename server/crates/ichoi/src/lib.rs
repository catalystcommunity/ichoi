//! Ichoi server crate. The binary (`main.rs`) is a thin shell over this library so that
//! integration tests can exercise handlers as plain functions (§12).

pub mod app;
pub mod art;
pub mod artwork;
pub mod artwork_discovery;
pub mod audio;
pub mod auth;
pub mod autosignin;
pub mod cli;
pub mod config;
pub mod db;
pub mod deletion;
pub mod federation;
pub mod handlers;
pub mod install;
pub mod media;
mod music_folders;
pub mod satellite;
pub mod scan;
pub mod server;
pub mod tls;
pub mod transport;

pub fn version() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../version/VERSION.txt"
    ))
    .trim()
}
