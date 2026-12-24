//! What each system does behind the calls: `emit` and `listen`, one module a system.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::{emit, listen};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{emit, listen};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{emit, listen};

#[cfg(not(target_os = "linux"))]
mod unsupported;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) use unsupported::{emit, listen};
