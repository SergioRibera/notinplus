//! Top-level screens.

pub mod collab;
pub mod collections;
pub mod home;
pub mod incompatible;
pub mod map;
pub mod mesa;
// Hot reload wants hot-patchable fn components, not the closures the
// harness renders.
#[cfg(all(test, not(feature = "hotreload")))]
mod preview;
pub mod search;
pub mod settings;
pub mod trash;
