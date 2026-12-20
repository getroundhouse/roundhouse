//! Records of a terminal's shell and the job it runs in front, which can outlast the shell, so the provider stops them
//! if the worker is killed. A background job isn't recorded, so it outlives a killed worker unless the hangup ends it.

mod keeping;
#[cfg(test)]
mod tests;

pub(super) use keeping::ProcessRecords;
