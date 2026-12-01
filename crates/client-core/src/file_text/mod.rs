//! No IO: this says which pages to fetch, and whoever owns the connection fetches them, as `OpenFile` does. What it
//! holds never goes stale, since a commit, named by its full object ID, holds the same file for good.

#[cfg(test)]
mod laws;

mod pages;
pub use pages::FileText;
