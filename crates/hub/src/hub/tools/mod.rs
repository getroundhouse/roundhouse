//! A worker asks only for its own workspace, which the hub knows, so a tool reaches that workspace and nothing else.

#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod computer_tests;
#[cfg(test)]
mod tests;

mod computer;
mod tool_calls;
