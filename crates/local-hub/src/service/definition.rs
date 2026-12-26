use std::path::PathBuf;

pub const ARGUMENTS: [&str; 2] = ["hub", "--service"];

pub struct Service {
    pub user: String,
    /// Through the service's link to the build it runs, so placing a new build moves the service to it.
    pub program: PathBuf,
    /// Starts the program on a Mac, at a path that no update changes. `None` for a release from before there was one.
    pub launcher: Option<PathBuf>,
    /// The hub's data directory, so the hub never holds the directory the install ran in.
    pub working_dir: PathBuf,
    pub log: PathBuf,
    pub environment: Vec<(&'static str, String)>,
}

/// A service whose paths have what each service manager's files escape: a space, `&`, `%` and a quote.
#[cfg(test)]
pub(crate) fn escaping() -> Service {
    let data = PathBuf::from("/Users/a & b/Library/Application Support/roundhouse");
    Service {
        user: "agent".to_owned(),
        program: data.join("service/current/roundhoused"),
        launcher: Some("/usr/local/lib/a & b/launcher".into()),
        working_dir: data.clone(),
        log: data.join("hub.log"),
        environment: vec![("HOME", "/Users/a & b".to_owned()), ("PATH", "/usr/bin:/opt/100%\"x\"".to_owned())],
    }
}
