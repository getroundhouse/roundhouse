//! An agent's start of a workspace in its own project, which its chat follows until the new chat's agent has its
//! prompt. The hub records it and answers at once, then makes the workspace and sends the prompt as the app's New
//! workspace and the person's first prompt would.

mod asking;
mod carrying_on;
mod files;
mod repositories;

#[cfg(test)]
mod tests;
