//! Telling whether a service runs a data directory's hub, by the data directory its definition gives the hub in its
//! environment.

use std::io;
use std::path::{Path, PathBuf};

use super::{Manager, launchd, systemd};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub manager: Manager,
    pub path: PathBuf,
}

impl Definition {
    pub fn of_this_machine() -> Option<Self> {
        Manager::THIS.map(|manager| Definition { manager, path: manager.definition().to_path_buf() })
    }

    /// One that can't be read fails, rather than be taken for none, since a client would then start a hub in its
    /// service's place.
    pub fn runs(&self, data_dir: &Path) -> io::Result<bool> {
        let text = match std::fs::read(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(reading(&self.path, &e)),
        };
        let runs = match self.manager {
            Manager::Launchd => launchd::data_dir(&text),
            Manager::Systemd => systemd::data_dir(&text),
        }
        .map_err(|e| reading(&self.path, &e))?;
        Ok(runs.is_some_and(|runs| same_dir(&runs, data_dir)))
    }
}

pub fn installed_for(definition: Option<&Definition>, data_dir: &Path) -> io::Result<Option<Manager>> {
    match definition {
        Some(definition) if definition.runs(data_dir)? => Ok(Some(definition.manager)),
        Some(_) | None => Ok(None),
    }
}

fn reading(path: &Path, e: &io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("reading the hub's service at {}: {e}", path.display()))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::{Service, escaping};

    fn for_data_dir(data_dir: &Path) -> Service {
        let mut service = escaping();
        service.environment.push((protocol::paths::ENV_HOME, data_dir.to_string_lossy().into_owned()));
        service
    }

    fn written(manager: Manager, service: &Service) -> String {
        match manager {
            Manager::Launchd => launchd::launch_daemon(service),
            Manager::Systemd => systemd::systemd_unit(service),
        }
    }

    /// With what each manager's files escape in the data directory's name.
    #[test]
    fn a_service_runs_the_hub_of_the_data_directory_its_definition_gives_and_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("a & b's \"100%\" data");
        std::fs::create_dir_all(&data_dir).unwrap();
        for manager in [Manager::Launchd, Manager::Systemd] {
            let definition = Definition { manager, path: dir.path().join("definition") };
            std::fs::write(&definition.path, written(manager, &for_data_dir(&data_dir))).unwrap();

            let runs = |data_dir: &Path| definition.runs(data_dir).unwrap();

            assert!(runs(&data_dir), "{manager:?}");
            // On a Mac, the temporary directory is under `/var`, a link to `/private/var`.
            assert!(runs(&data_dir.canonicalize().unwrap()), "{manager:?}, spelled another way");
            assert!(!runs(&dir.path().join("another")), "{manager:?}, another user's");
            std::fs::write(&definition.path, written(manager, &escaping())).unwrap();
            assert!(!runs(&data_dir), "{manager:?}, giving no data directory");
        }
    }

    #[test]
    fn a_definition_that_isnt_there_is_no_service_and_one_that_cant_be_read_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let launchd = Definition { manager: Manager::Launchd, path: dir.path().join("hub.plist") };

        assert!(!launchd.runs(&data_dir).unwrap());
        std::fs::write(&launchd.path, "<plist><dict><key>Label</key>").unwrap();
        assert!(launchd.runs(&data_dir).is_err());
        let unit = Definition { manager: Manager::Systemd, path: dir.path().join("hub.service") };
        std::fs::write(&unit.path, [0xff, 0xfe]).unwrap();
        assert!(unit.runs(&data_dir).is_err());
    }
}
