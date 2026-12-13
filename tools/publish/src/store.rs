//! Where releases are published: a bucket, through the AWS CLI and its S3 API, which no cache sits in front of, or a
//! folder standing in for one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{fs, io};

use anyhow::Context as _;
use serde::Deserialize;

pub(crate) trait Store {
    /// `None` where nothing is published under `key`.
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>>;

    /// How long what's published under `key` is, without reading it, and `None` where nothing is.
    fn size(&self, key: &str) -> anyhow::Result<Option<u64>>;

    fn put(&self, key: &str, from: &Path, content_type: &str) -> anyhow::Result<()>;

    /// Does nothing where nothing is published under `key`.
    fn delete(&self, key: &str) -> anyhow::Result<()>;
}

/// `s3://BUCKET`, with where its S3 API is from `environment`, or a folder.
pub(crate) fn open(store: &str, environment: &dyn Fn(&str) -> Option<String>) -> anyhow::Result<Box<dyn Store>> {
    let Some(bucket) = store.strip_prefix("s3://") else {
        return Ok(Box::new(Folder(PathBuf::from(store))));
    };
    let set = |name: &str| environment(name).with_context(|| format!("a bucket needs {name}, which isn't set"));
    Ok(Box::new(Bucket { name: bucket.to_owned(), endpoint: set("S3_ENDPOINT")?, region: set("S3_REGION")? }))
}

pub(crate) struct Folder(pub(crate) PathBuf);

impl Store for Folder {
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let path = self.0.join(key);
        match fs::read(&path) {
            Ok(held) => Ok(Some(held)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    fn size(&self, key: &str) -> anyhow::Result<Option<u64>> {
        let path = self.0.join(key);
        match fs::metadata(&path) {
            Ok(held) => Ok(Some(held.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("looking up {}", path.display())),
        }
    }

    fn put(&self, key: &str, from: &Path, _content_type: &str) -> anyhow::Result<()> {
        let path = self.0.join(key);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
        }
        fs::copy(from, &path).with_context(|| format!("copying {} to {}", from.display(), path.display()))?;
        Ok(())
    }

    fn delete(&self, key: &str) -> anyhow::Result<()> {
        let path = self.0.join(key);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(e).with_context(|| format!("deleting {}", path.display()))
            }
            _ => Ok(()),
        }
    }
}

struct Bucket {
    name: String,
    endpoint: String,
    region: String,
}

impl Bucket {
    /// Runs one call of the S3 API, with what `with` adds to name the object.
    fn aws(&self, call: &str, with: impl FnOnce(&mut Command)) -> anyhow::Result<Output> {
        let mut command = Command::new("aws");
        command.args(["s3api", "--endpoint-url", &self.endpoint, "--region", &self.region, call]);
        with(&mut command);
        command.args(["--bucket", &self.name]);
        // Not every S3-compatible store takes the AWS CLI's newer default checksums.
        command.env("AWS_REQUEST_CHECKSUM_CALCULATION", "when_required");
        command.env("AWS_RESPONSE_CHECKSUM_VALIDATION", "when_required");
        command.output().with_context(|| format!("running the AWS CLI's {call}"))
    }
}

/// What `head-object` prints of an object, of which this reads only its length.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "ContentLength")]
    content_length: u64,
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

impl Store for Bucket {
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let folder = tempfile::tempdir().context("making a folder to download into")?;
        let path = folder.path().join("object");
        let done = self.aws("get-object", |command| {
            command.args(["--key", key]).arg(&path);
        })?;
        if !done.status.success() {
            let why = said(&done);
            anyhow::ensure!(why.contains("(NoSuchKey)"), "couldn't read {key}: {why}");
            return Ok(None);
        }
        fs::read(&path).map(Some).with_context(|| format!("reading what was downloaded of {key}"))
    }

    fn size(&self, key: &str) -> anyhow::Result<Option<u64>> {
        let done = self.aws("head-object", |command| {
            command.args(["--key", key]);
        })?;
        if !done.status.success() {
            let why = said(&done);
            anyhow::ensure!(why.contains("(404)") || why.contains("(NoSuchKey)"), "couldn't look up {key}: {why}");
            return Ok(None);
        }
        let head: Head =
            serde_json::from_slice(&done.stdout).with_context(|| format!("reading what the AWS CLI said of {key}"))?;
        Ok(Some(head.content_length))
    }

    fn put(&self, key: &str, from: &Path, content_type: &str) -> anyhow::Result<()> {
        // Not cached, since a run that stopped early uploads a package again, and a feed or a list changes in place.
        let done = self.aws("put-object", |command| {
            command.args(["--key", key, "--body"]).arg(from);
            command.args(["--content-type", content_type, "--cache-control", "no-cache"]);
        })?;
        anyhow::ensure!(done.status.success(), "couldn't upload {key}: {}", said(&done));
        Ok(())
    }

    fn delete(&self, key: &str) -> anyhow::Result<()> {
        let done = self.aws("delete-object", |command| {
            command.args(["--key", key]);
        })?;
        anyhow::ensure!(done.status.success(), "couldn't delete {key}: {}", said(&done));
        Ok(())
    }
}
