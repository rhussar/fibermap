//! FiberMap core library: parsing, geometry, storage, export, rendering and the egui UI.
//!
//! The whole crate is `#![forbid(unsafe_code)]`: every byte of input handling is memory-safe Rust.
#![forbid(unsafe_code)]

pub mod activity;
pub mod app;
pub mod basemap;
pub mod error;
pub mod export;
pub mod geom;
pub mod kml;
pub mod model;
pub mod model_iter;
pub mod render;
pub mod store;
pub mod tasks;
pub mod ui;
pub mod viewport;
