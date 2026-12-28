use std::convert::Infallible;
use std::fs::File;
use std::io;
use std::io::{Read, Write as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("couldn't fetch {url}: {source}")]
    Request { url: String, source: ureq::Error },
    /// It answered with something other than the file, such as 404, or a redirect that isn't followed.
    #[error("{url} answered {status} rather than the file")]
    Status { url: String, status: u16 },
    #[error("couldn't read {url}: {source}")]
    Read { url: String, source: io::Error },
    #[error("{url} ended after {got_bytes} of its {expected_bytes} bytes")]
    CutShort { url: String, expected_bytes: u64, got_bytes: u64 },
    #[error("{url} is longer than the {limit_bytes} bytes it should be")]
    TooLong { url: String, limit_bytes: u64 },
    #[error("couldn't save {path}: {source}")]
    Save { path: PathBuf, source: io::Error },
}

impl FetchError {
    pub fn timed_out(&self) -> bool {
        match self {
            Self::Request { source, .. } => matches!(source, ureq::Error::Timeout(_)),
            // A body's reader gives ureq's error inside an I/O error.
            Self::Read { source, .. } => {
                let inner = source.get_ref().and_then(|inner| inner.downcast_ref::<ureq::Error>());
                matches!(inner, Some(ureq::Error::Timeout(_)))
            }
            Self::Status { .. } | Self::CutShort { .. } | Self::TooLong { .. } | Self::Save { .. } => false,
        }
    }
}

/// A fetch that starts on HTTPS stays on it, wherever a redirect sends it.
pub struct Fetcher {
    agent: ureq::Agent,
}

impl Fetcher {
    /// A fetcher for a small file, from exactly where it's asked for: `timeout` is for the whole of each request, and a
    /// redirect isn't followed, so it's an answer like any other.
    pub fn new(timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder().timeout_global(Some(timeout)).max_redirects(0);
        Self { agent: config.http_status_as_error(false).build().into() }
    }

    /// A fetcher for a big file, from a host that may redirect to its storage, as Hugging Face does: a request goes on
    /// for as long as each read comes within `stalled`.
    pub fn for_big_files(stalled: Duration) -> Self {
        Self::for_big_files_within(stalled, None)
    }

    /// Also bound the whole request, redirects and response body included, for a caller with a deadline.
    pub fn for_big_files_within(stalled: Duration, within: Option<Duration>) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(stalled))
            .timeout_per_read(Some(stalled))
            .timeout_global(within);
        Self { agent: config.http_status_as_error(false).build().into() }
    }

    pub(crate) fn get(&self, url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent.get(url).config().https_only(url.starts_with("https://")).build()
    }

    pub fn bytes(&self, url: &str, limit_bytes: u64) -> Result<Vec<u8>, FetchError> {
        let mut body = Vec::new();
        let ControlFlow::Continue(_) = read_at_most(url, self.call(url)?, limit_bytes, |chunk| {
            body.extend_from_slice(chunk);
            Ok(ControlFlow::<Infallible>::Continue(()))
        })?;
        Ok(body)
    }

    /// Sends `json`, and returns the answer's status and body, whatever the status is.
    pub fn post_json(&self, url: &str, json: &str, limit_bytes: u64) -> Result<(u16, Vec<u8>), FetchError> {
        let request = self.agent.post(url).config().https_only(url.starts_with("https://")).build();
        let response = request
            .content_type("application/json")
            .send(json)
            .map_err(|source| FetchError::Request { url: url.to_string(), source })?;
        let status = response.status().as_u16();
        let mut body = Vec::new();
        let ControlFlow::Continue(_) = read_at_most(url, response, limit_bytes, |chunk| {
            body.extend_from_slice(chunk);
            Ok(ControlFlow::<Infallible>::Continue(()))
        })?;
        Ok((status, body))
    }

    /// Fetches `length` bytes from `start`, from a server that answers ranges. A server that sends the whole file, or
    /// less than was asked for, is refused.
    pub fn range(&self, url: &str, start: u64, length: u64) -> Result<Vec<u8>, FetchError> {
        let Some(last) = length.checked_sub(1).map(|rest| start + rest) else { return Ok(Vec::new()) };
        // As it's stored, since a range of a compressed answer isn't a range of the file.
        let request =
            self.get(url).header("Accept-Encoding", "identity").header("Range", format!("bytes={start}-{last}"));
        let mut body = Vec::new();
        let ControlFlow::Continue(got_bytes) =
            read_at_most(url, answer(url, request, |status| status == 206)?, length, |chunk| {
                body.extend_from_slice(chunk);
                Ok(ControlFlow::<Infallible>::Continue(()))
            })?;
        if got_bytes < length {
            return Err(FetchError::CutShort { url: url.to_string(), expected_bytes: length, got_bytes });
        }
        Ok(body)
    }

    /// How long the file at `url` is, as its host says without sending it, and `None` where it says no length.
    pub fn size(&self, url: &str) -> Result<Option<u64>, FetchError> {
        let request = self.agent.head(url).config().https_only(url.starts_with("https://")).build();
        let response = answer(url, request, |status| status == 200)?;
        let length = response.headers().get("content-length").and_then(|length| length.to_str().ok());
        Ok(length.and_then(|length| length.parse().ok()))
    }

    /// What's written of a body that isn't `size_bytes` long is left for the caller to remove.
    /// Reports the total bytes saved after each write, after decompression.
    pub fn to_file(
        &self,
        url: &str,
        to: &Path,
        size_bytes: u64,
        mut progress: impl FnMut(u64),
    ) -> Result<(), FetchError> {
        let response = self.call(url)?;
        let saving = |source| FetchError::Save { path: to.to_path_buf(), source };
        let mut file = File::create(to).map_err(saving)?;
        let mut written = 0;
        let ControlFlow::Continue(got_bytes) = read_at_most(url, response, size_bytes, |chunk| {
            file.write_all(chunk).map_err(saving)?;
            written += chunk.len() as u64;
            progress(written);
            Ok(ControlFlow::<Infallible>::Continue(()))
        })?;
        if got_bytes < size_bytes {
            return Err(FetchError::CutShort { url: url.to_string(), expected_bytes: size_bytes, got_bytes });
        }
        Ok(())
    }

    pub(crate) fn call(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, FetchError> {
        answer(url, self.get(url), |status| status == 200)
    }
}

pub(crate) fn answer(
    url: &str,
    request: ureq::RequestBuilder<ureq::typestate::WithoutBody>,
    takes: impl FnOnce(u16) -> bool,
) -> Result<ureq::http::Response<ureq::Body>, FetchError> {
    let response = request.call().map_err(|source| FetchError::Request { url: url.to_string(), source })?;
    match response.status().as_u16() {
        status if takes(status) => Ok(response),
        status => Err(FetchError::Status { url: url.to_string(), status }),
    }
}

/// Reads one byte past `limit_bytes` at most, so a longer body is refused, rather than cut to fit or read whole.
pub(crate) fn read_at_most<B>(
    url: &str,
    response: ureq::http::Response<ureq::Body>,
    limit_bytes: u64,
    mut write: impl FnMut(&[u8]) -> Result<ControlFlow<B>, FetchError>,
) -> Result<ControlFlow<B, u64>, FetchError> {
    let mut body = response.into_body().into_reader().take(limit_bytes.saturating_add(1));
    let (mut buffer, mut got_bytes) = (vec![0; 1 << 16], 0);
    loop {
        let read = body.read(&mut buffer).map_err(|source| FetchError::Read { url: url.to_string(), source })?;
        if read == 0 {
            return Ok(ControlFlow::Continue(got_bytes));
        }
        got_bytes += read as u64;
        if got_bytes > limit_bytes {
            return Err(FetchError::TooLong { url: url.to_string(), limit_bytes });
        }
        if let ControlFlow::Break(stop) = write(&buffer[..read])? {
            return Ok(ControlFlow::Break(stop));
        }
    }
}
