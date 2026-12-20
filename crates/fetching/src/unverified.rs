use std::convert::Infallible;
use std::fs::File;
use std::io::{self, Write as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::Fetcher;
use super::fetcher::read_at_most;
use crate::FetchError;

impl Fetcher {
    /// A file whose publisher gives nothing to check it against, neither a size nor a digest, so it's only as
    /// trustworthy as the connection it came over. Every other download is checked, with
    /// [`checked_file`](Self::checked_file) or [`to_file`](Self::to_file), and this is only for one there's no other
    /// way to get, such as Chrome for Testing.
    ///
    /// It's written to `to`'s `.part`, and put at `to` only once the body is as long as the server said and no longer
    /// than `limit_bytes`. A fetch that fails leaves neither. Returns how long it is.
    pub fn unverified_file(&self, url: &str, to: &Path, limit_bytes: u64) -> Result<u64, FetchError> {
        let part = PathBuf::from(format!("{}.part", to.display()));
        let fetched = self.whole(url, &part, limit_bytes).and_then(|got_bytes| {
            std::fs::rename(&part, to).map_err(saving(to))?;
            Ok(got_bytes)
        });
        if fetched.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        fetched
    }

    fn whole(&self, url: &str, part: &Path, limit_bytes: u64) -> Result<u64, FetchError> {
        let response = self.call(url)?;
        let mut file = File::create(part).map_err(saving(part))?;
        let ControlFlow::Continue(got_bytes) = read_at_most(url, response, limit_bytes, |chunk| {
            file.write_all(chunk).map_err(saving(part))?;
            Ok(ControlFlow::<Infallible>::Continue(()))
        })?;
        file.sync_all().map_err(saving(part))?;
        Ok(got_bytes)
    }
}

fn saving(path: &Path) -> impl FnOnce(io::Error) -> FetchError + '_ {
    move |source| FetchError::Save { path: path.to_path_buf(), source }
}
