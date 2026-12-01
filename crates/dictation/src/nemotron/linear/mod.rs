//! A linear layer, `out = x * weight^T + bias`, row by row, through Accelerate's BLAS on Apple's systems, so even
//! unoptimized debug builds run in microseconds, and in portable Rust elsewhere.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod accelerate;
#[cfg(any(not(any(target_os = "macos", target_os = "ios")), test))]
mod portable;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(super) use accelerate::linear_rows;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub(super) use portable::linear_rows;

#[cfg(all(any(target_os = "macos", target_os = "ios"), test))]
mod tests;
