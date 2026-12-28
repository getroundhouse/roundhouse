//! A worker an earlier hub left running can be another build. It's kept while anything in its workspace is at work, so
//! an update never cuts an agent short.

mod build_records;
#[cfg(test)]
mod tests;
