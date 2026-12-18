//! Cas d'usage et ports (traits) de shellingUnicorns.

pub mod errors;
pub mod grid;
pub mod ports;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
