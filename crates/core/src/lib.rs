//! Shared pieces of Nonet: config file, launch codes and theme tokens.

pub mod codes;
pub mod apps;
pub mod config;
pub mod icon;
pub mod paths;
pub mod theme;

pub use config::{Config, Kind, Pinned, Shortcut};
