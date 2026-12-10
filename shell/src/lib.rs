#![recursion_limit = "512"]
//! The editor without a toolkit: commands in (`app::command`), state out as JSON (`app::App::publish`).
//! A front-end (Qt, Swift) is a [`Host`]: it runs messages on its UI thread and keeps the frames.

pub mod app;
pub mod hdr;
pub mod i18n;
pub mod instance;
pub mod settings;
pub mod timers;
pub mod view;

use std::sync::Arc;

pub use app::{App, Msg, Published, command};

/// What the editor needs of its front-end. Called from any thread.
pub trait Host: Send + Sync + 'static {
    /// Runs `msg` through the editor on the UI thread, later.
    fn send(&self, msg: Msg);
    /// Keeps an RGBA8 (RGBA16F with `half`) frame under `key` ("photo", "roll/3"…).
    fn set_image(&self, key: &str, pixels: Vec<u8>, width: u32, height: u32, half: bool);
    /// Forgets the frame under `key`.
    fn drop_image(&self, key: &str);
    /// Makes the frame under `key` smaller: out of sight.
    fn shrink_image(&self, key: &str);
}

/// Where worker threads and timers send their messages: the front-end's UI thread.
pub type Tx = Arc<dyn Host>;
