//! Draws figures: on the GPU normally, or in software for Windows 7.

#[cfg(any(test, all(windows, feature = "win7")))]
mod soft_core;
#[cfg(all(windows, feature = "win7"))]
mod soft;
#[cfg(all(windows, feature = "win7"))]
pub use soft::*;

#[cfg(not(all(windows, feature = "win7")))]
mod gpu;
#[cfg(not(all(windows, feature = "win7")))]
pub use gpu::*;
