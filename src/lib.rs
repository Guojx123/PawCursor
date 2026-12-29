//! The parts of the cat that know nothing about the operating system.

#![allow(clippy::manual_is_multiple_of, clippy::unnecessary_map_or, clippy::chunks_exact_to_as_chunks)]

pub mod cat;
pub mod figure;
pub mod morphology;
pub mod pet;
pub mod pose;
#[cfg(any(feature = "desktop", feature = "win7"))]
pub mod preview;
#[cfg(any(feature = "desktop", feature = "win7"))]
pub mod render;
pub mod signals;
pub mod volume;
