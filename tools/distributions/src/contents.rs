use serde::Serialize;

use crate::target::{System, Target};

/// Paths are relative to the installed program directory for a desktop and to the archive root otherwise.
/// The Mac desktop nests the same sealed hub bundle that goes in the standalone archive.
#[derive(Debug, Serialize)]
pub struct Contents {
    pub programs: Vec<Program>,
    pub resources: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct Program {
    pub package: &'static str,
    pub binary: &'static str,
    /// Filename in the native build before the packager installs it at `path`.
    pub built_name: String,
    pub path: String,
}

impl Program {
    fn new(package: &'static str, binary: &'static str, path: &str) -> Self {
        Self { package, binary, built_name: binary.to_owned(), path: path.to_owned() }
    }
}

/// The one program no build makes, as `docs/decisions/launcher-on-a-mac.md` says.
pub const LAUNCHER: &str = "Roundhouse Hub.app/Contents/Helpers/Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub";
pub const LIBRARY: &str = "libroundhouse_now_playing.dylib";
/// In a Mac's app these are in `Contents/Resources`, and beside the programs elsewhere.
pub const NOTICES: &[&str] = &["minicbor.txt", "zstd.txt", "duckdb.txt"];
pub const ONNX_NOTICES: &[&str] = &[
    "onnxruntime-LICENSE.txt",
    "onnxruntime-ThirdPartyNotices.txt",
    "onnxruntime-eigen-source.txt",
    "onnxruntime-eigen-s390x-build-werror.patch",
    "onnxruntime-eigen-sse2-pcmp-lt-int64-sign.patch",
];

impl Contents {
    pub fn program(&self, package: &str) -> anyhow::Result<&Program> {
        self.programs
            .iter()
            .find(|program| program.package == package)
            .ok_or_else(|| anyhow::anyhow!("no program from {package} in this distribution"))
    }

    pub fn single_program(&self) -> anyhow::Result<&Program> {
        let [program] = self.programs.as_slice() else { anyhow::bail!("expected a single program") };
        Ok(program)
    }

    pub(crate) fn desktop(target: Target) -> Self {
        let mut contents = Self::local(target);
        contents.programs.insert(0, target.program("desktop", "roundhouse-desktop"));
        match target.system() {
            System::Mac => contents.resources.extend([LIBRARY, "UpdateMac", "sq.version"]),
            System::Linux => {
                contents.resources.extend(["libonnxruntime.so", "UpdateNix"]);
                contents.resources.extend_from_slice(NOTICES);
                contents.resources.extend_from_slice(ONNX_NOTICES);
            }
            System::Windows => {
                contents.resources.extend(["onnxruntime.dll", "sq.version"]);
                contents.resources.extend_from_slice(NOTICES);
                contents.resources.extend_from_slice(ONNX_NOTICES);
            }
        }
        contents
    }

    pub(crate) fn local(target: Target) -> Self {
        let (hub, worker, resources) = match target.system() {
            System::Mac => (
                Program::new("daemon", "roundhoused", "Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub"),
                Program::new(
                    "worker-app",
                    "roundhouse-worker",
                    "Roundhouse Hub.app/Contents/Helpers/Roundhouse Worker",
                ),
                vec![
                    "Roundhouse Hub.app/Contents/Info.plist",
                    "Roundhouse Hub.app/Contents/Resources/AppIcon.icns",
                    LAUNCHER,
                ],
            ),
            System::Linux | System::Windows => {
                (target.program("daemon", "roundhoused"), target.program("worker-app", "roundhouse-worker"), vec![])
            }
        };
        Self { programs: vec![hub, worker, target.program("cli", "roundhouse")], resources }
    }

    pub(crate) fn worker() -> Self {
        // Providers check both this name and the version line it selects.
        Self { programs: vec![Program::new("worker-app", "roundhouse-worker", "roundhoused")], resources: vec![] }
    }

    pub(crate) fn microsandbox() -> Self {
        Self {
            programs: vec![Program::new("microsandbox-provider", "roundhouse-microsandbox", "roundhouse-microsandbox")],
            resources: vec![],
        }
    }
}

impl Target {
    fn program(self, package: &'static str, binary: &'static str) -> Program {
        let path = match self.system() {
            System::Windows => format!("{binary}.exe"),
            System::Mac | System::Linux => binary.to_owned(),
        };
        Program { package, binary, built_name: path.clone(), path }
    }
}
