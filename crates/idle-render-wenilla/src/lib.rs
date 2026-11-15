//! The renderer port implemented on the wenilla fork's engine, `benilla-world`.
//!
//! Implements spec 01 §4.4, spec 10 §3.3 and ADR-0006; the pin is in `WENILLA.md`.
//! Tags: ARCH-001, ARCH-030, PRES-010, PRES-012, PRES-013.
//!
//! # Use
//!
//! ```no_run
//! use bevy::prelude::*;
//! use idle_render::Renderer;
//!
//! let mut app = App::new();
//! let data = Some("/path/to/WoW/Data".into());
//! let renderer = idle_render_wenilla::install(&mut app, data, Window::default());
//! let boxed: Box<dyn Renderer> = Box::new(renderer);
//! # drop(boxed);
//! ```
//!
//! [`WenillaRenderer`] answers the port from plain data and queues what is to be done; the systems
//! [`install`] adds move that to the engine. Run the engine with `--profile wenilla`.

mod bodies;
mod combat_text;
mod engine;
mod front;
mod fx;
mod images;
mod load;
mod models;
mod names;
mod port;
mod probe;
mod shadows;
mod shake;
mod stats;
mod studio;
mod studio_light;

pub use engine::install;
pub use images::{PortImage, WenillaImages, client_font, client_image};
pub use port::WenillaRenderer;
#[cfg(not(target_arch = "wasm32"))]
pub use probe::gpu_probe;
pub use stats::{FrameSample, FrameStatsPlugin, FrameWindow, Spread, gpu_spans};
