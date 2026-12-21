//! The release bucket or a folder standing in for it.

use std::path::PathBuf;
use std::{fs, io};

use anyhow::Context as _;

use crate::s3::Bucket;

pub(crate) trait Store: Sync {
    /// `None` where nothing is published under `key`.
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>>;

    /// How long what's published under `key` is, without reading it, and `None` where nothing is.
    fn size(&self, key: &str) -> anyhow::Result<Option<u64>>;

    fn put(&self, key: &str, data: Vec<u8>, content_type: &'static str) -> anyhow::Result<()>;

    /// Copies an uploaded object within the bucket, keeping its content type and cache policy.
    fn copy(&self, from: &str, to: &str) -> anyhow::Result<()>;

    /// Does nothing where nothing is published under `key`.
    fn delete(&self, key: &str) -> anyhow::Result<()>;
}

/// `s3://BUCKET`, with where its S3 API is from `environment`, or a folder.
pub(crate) fn open(store: &str, environment: &dyn Fn(&str) -> Option<String>) -> anyhow::Result<Box<dyn Store>> {
    let Some(bucket) = store.strip_prefix("s3://") else {
        return Ok(Box::new(Folder(PathBuf::from(store))));
    };
    Ok(Box::new(Bucket::open(bucket, environment)?))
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

    fn put(&self, key: &str, data: Vec<u8>, _content_type: &'static str) -> anyhow::Result<()> {
        let path = self.0.join(key);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
        }
        fs::write(&path, data).with_context(|| format!("writing {}", path.display()))
    }

    fn copy(&self, from: &str, to: &str) -> anyhow::Result<()> {
        if let Some(folder) = self.0.join(to).parent() {
            fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
        }
        fs::copy(self.0.join(from), self.0.join(to)).with_context(|| format!("copying {from} to {to}"))?;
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
