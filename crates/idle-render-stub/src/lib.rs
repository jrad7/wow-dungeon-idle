//! The renderer port drawn with Bevy primitives and no client data: a floor and walls, capsules,
//! tweens, coloured balls and rings, letter tiles and nameplates, and a studio camera for models drawn
//! apart from the world (spec 10 §3.3 `set_studio`). The game must run end to end on this
//! (`[ARCH-031]`), and a second implementation keeps the port from taking wenilla's shape
//! (ADR-0006, Phase 3 D2).
//!
//! Implements spec 01 §4.4 and spec 10 §3.3.
//! Tags: ARCH-031, PRES-010, PRES-011, PRES-013.
//!
//! # Use
//!
//! ```no_run
//! use bevy::prelude::*;
//! use idle_render::Renderer;
//! use idle_render_stub::StubRenderer;
//!
//! let renderer = StubRenderer::new();
//! let mut app = App::new();
//! app.add_plugins((DefaultPlugins, renderer.plugin()));
//! let boxed: Box<dyn Renderer> = Box::new(renderer);
//! # drop(boxed);
//! ```
//!
//! [`StubRenderer`] answers the port at once from plain data and queues what is to be
//! drawn; [`StubPlugin`]'s systems drain that queue in `PostUpdate`, so any `Update` system
//! may call the port and see the result that frame.

mod motion;
mod port;
mod scene;

pub use idle_render::tile::TILE_SIZE;
pub use port::StubRenderer;
pub use scene::{
    AuraRing, FloorMarker, Nameplate, STUDIO_LAYER, SpellBolt, StubImages, StubModel, StubPlugin,
    StudioCamera, StudioView, WallMarker, class_colour, headless_plugins,
};
