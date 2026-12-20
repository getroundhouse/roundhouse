use std::path::{Path, PathBuf};

/// Each file under a folder, as a bundle is, by its path from there, sorted, and none for a file.
pub fn files_under(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return Vec::new();
    }
    let failed = |e: std::io::Error| -> ! { panic!("couldn't read {}: {e}", path.display()) };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(path).unwrap_or_else(|e| failed(e)) {
        let entry = entry.unwrap_or_else(|e| failed(e));
        if entry.file_type().unwrap_or_else(|e| failed(e)).is_dir() {
            files.extend(files_under(&entry.path()).into_iter().map(|below| Path::new(&entry.file_name()).join(below)));
        } else {
            files.push(entry.file_name().into());
        }
    }
    files.sort();
    files
}
