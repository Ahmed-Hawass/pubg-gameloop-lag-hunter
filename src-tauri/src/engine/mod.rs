// engine/mod.rs - the brain: sampling, detection, diagnosis, session, storage, settings, logging, system, tweaks, elevation, cleanup, window geometry
pub mod cleanup;
pub mod detector;
pub mod diagnoser;
pub mod display_names;
pub mod elevate;
pub mod emulator;
pub mod error;
pub mod icons;
pub mod logging;
pub mod prockill;
pub mod sampler;
pub mod session;
pub mod settings;
pub mod startup;
pub mod storage;
pub mod system;
pub mod tweaks;
pub mod types;
pub mod update;
pub mod version;
pub mod window_state;

/// The one true version string - set by tauri-build from tauri.conf.json
/// (releases are tagged by hand when attaching to a GitHub release). Read
/// this instead of hardcoding "1.0.0" in yet another place.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
