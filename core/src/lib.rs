//! Gallery Syncher's core: sources, destinations and the transfer between them (SPECIFICATION.md).

/// The version this was built as (core/build.rs): About, the command line, AI assistants and servers are told this one.
pub const VERSION: &str = env!("GS_VERSION");

pub mod albums;
pub mod apple_export;
pub mod asset;
pub mod folder;
pub mod google;
pub mod icloud_folder;
pub mod immich;
pub mod immich_route;
pub mod local_ai;
pub mod media_date;
pub mod photos;
pub mod route;
pub mod state;
pub mod store;
pub mod takeout;
pub mod takeout_match;
pub mod thumb;
pub mod transfer;
pub mod vault;
pub mod xmp;
