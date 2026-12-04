//! ClueHost's game library: finds the games installed from each store with their art, keeps
//! the user's library choices, and optimizes a game with the NVIDIA app for a stream (and
//! always puts the user's own settings back).

pub mod art;
pub mod display;
pub mod model;
pub mod nvidia;
pub mod optimize;
pub mod paths;
pub mod procs;
pub mod providers;
pub mod reg;
pub mod settings;
pub mod sync;
pub mod vdf;

pub use model::{parse_key, Art, Game, Launch, Source};

/// Every installed game of every store, sorted by store then name.
pub fn scan_all() -> Vec<Game> {
    providers::scan_all()
}
