//! Chrome for Testing itself, as the hub runs it. CI fetches the build and starts it once before the tests, with
//! `cargo run -p browser --example chrome_for_tests`, so each test only starts it. Run alone, a test fetches the build.

mod acting;
mod addresses;
mod chrome;
mod contexts;
mod elements;
mod loading;
mod pages;
mod typing;
