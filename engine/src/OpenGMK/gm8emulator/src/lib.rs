//! Library root for the GameMaker Classic emulator.
//!
//! All modules live here so that both the desktop binary (`src/main.rs`) and the Android
//! entry point (`src/android_main.rs`) can share the same tree. [`run_game`] is the single
//! entry point used by both.

/// Version shown by the engine, the launcher and the debug overlay.
///
/// It is the project's own version, not the crate's: the crate keeps its upstream `0.2.0` so the
/// fork is easy to line up with OpenGMK, while the product is 1.0.
pub const VERSION: &str = "1.0";

mod action;
mod asset;
pub(crate) mod battle_diag;
pub(crate) mod battle_sync;
pub mod compat;
pub(crate) mod game;
pub(crate) mod game_ready;
mod gml;
mod handleman;
mod imgui_key_utils;
mod imgui_utils;
mod input;
mod input_latch;
mod instance;
mod instancelist;
mod math;
mod mods;
pub mod pad;
mod reloaded_online;
mod render;
mod tile;
mod types;
pub mod ui_assets;

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) mod gamepad;
mod util;

/// Servidor web local para jugar desde el navegador (`OPENGMK_WEB`).
pub(crate) mod web;

#[cfg(target_os = "android")]
mod android_main;

#[cfg(target_os = "ios")]
mod ios_main;

/// The on-screen touch controls and their customisable layout. Built on every target so the
/// `dump_layout` example can turn the built-in layout into the file the launcher app draws.
pub mod touch_controls;
pub mod touch_appearance;
pub mod touch_skin;
pub mod field_controls;
pub mod touch_navigation;
/// Enciende la interfaz tactil que el propio juego dibuja (1.9.3 y posteriores).
pub mod game_touch;

mod main_impl;

mod scan;

#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod test_hooks;

pub use main_impl::{help, run_game};

#[cfg(target_os = "android")]
pub use android_main::android_entry;
