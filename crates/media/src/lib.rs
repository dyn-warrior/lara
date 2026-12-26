//! Everything that touches real files: reading video, sound and pictures, building the frame
//! for a moment on the timeline, mixing the sound, and writing the finished video.
//!
//! Decoding and encoding are done by FFmpeg, run as a separate program and talked to through
//! pipes. None of its code is inside Lara.

pub mod aaf;
pub mod account;
pub mod addon_jobs;
pub mod addons;
pub mod apps;
pub mod aiboard;
pub mod agent;
pub mod agentapps;
pub mod ai;
pub mod analysis;
pub mod breakdown;
pub mod bridge;
pub mod browse;
pub mod claude;
pub mod clips;
pub mod connect;
pub mod download;
pub mod timeline;
pub mod studio3d;
pub mod comfy;
pub mod dsp;
pub mod dsp2;
pub mod export;
pub mod ffmpeg;
pub mod files;
pub mod fxpreview;
pub mod footage;
pub mod generate;
pub mod keep;
pub mod graphic;
pub mod insight;
pub mod manager;
pub mod mcp;
pub mod mcpserve;
pub mod motion;
pub mod workspace;
pub mod multicam;
pub mod picture;
pub mod queue;
pub mod relight;
pub mod genai;
pub mod rendercache;
mod seal;
pub mod sound;
pub mod settings;
pub mod speech;
pub mod stock;
pub mod styles;
pub mod sync;
pub mod tracking;
pub mod watch;

/// Errors here are sentences meant to be shown to the person using Lara.
pub type Result<T> = std::result::Result<T, String>;
