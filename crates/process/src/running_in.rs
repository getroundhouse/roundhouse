use std::path::{Path, PathBuf};

use crate::sys;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProgram {
    pub pid: u32,
    pub program: PathBuf,
}

/// On Windows, the processes likeliest to keep `folder` from being moved, since a file a process has open holds its
/// folder. One that holds it but runs from elsewhere, or whose current folder is in it, isn't found. On Unix, none,
/// since nothing a process has open keeps a folder from being moved.
pub fn running_in(folder: &Path) -> Vec<RunningProgram> {
    sys::running_programs().into_iter().filter(|running| inside(&running.program, folder)).collect()
}

fn inside(path: &Path, folder: &Path) -> bool {
    if cfg!(windows) {
        let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
        lower(path).starts_with(lower(folder))
    } else {
        path.starts_with(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_path_below_the_folder_is_inside_it() {
        let folder = std::env::temp_dir().join("ws").join("alder");

        assert!(inside(&folder.join("target").join("hub"), &folder));
        assert!(!inside(&folder.with_file_name("alder-2").join("hub"), &folder), "a name that only starts the same");
        assert!(!inside(&folder.with_file_name("birch").join("hub"), &folder));
    }

    #[cfg(windows)]
    #[test]
    fn a_process_running_from_a_program_in_the_folder_is_found() {
        let folder = tempfile::tempdir().unwrap();
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let program = folder.path().join("PING.EXE");
        std::fs::copy(system.join("PING.EXE"), &program).unwrap();
        let mut running = std::process::Command::new(&program)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let found = running_in(folder.path());
        let beside = running_in(&system.join("drivers"));

        running.kill().unwrap();
        running.wait().unwrap();
        assert!(found.iter().any(|it| it.pid == running.id() && it.program.ends_with("PING.EXE")), "{found:?}");
        assert!(beside.iter().all(|it| it.pid != running.id()), "{beside:?}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_no_paths_apart_by_case() {
        assert!(inside(Path::new(r"C:\WS\Alder\target\hub.exe"), Path::new(r"c:\ws\alder")));
        assert!(inside(Path::new(r"C:\ws\alder\target\hub.exe"), Path::new("C:/ws/alder")));
    }
}
