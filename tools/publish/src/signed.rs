//! Feeds, hub records and provider lists travel with a detached signature.

use std::fs;
use std::path::Path;

use anyhow::Context as _;

use crate::store::Store;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Signed {
    pub(crate) file: Vec<u8>,
    pub(crate) signature: Vec<u8>,
}

impl Signed {
    /// Read both locations together. The public copy comes first so it wins a tie.
    pub(crate) fn candidates(store: &dyn Store, name: &str) -> anyhow::Result<[(String, Option<Self>); 2]> {
        let staged = format!("staging/{name}");
        let (live, pending) = rayon::join(|| Self::get(store, name), || Self::get(store, &staged));
        Ok([(name.to_owned(), live?), (staged, pending?)])
    }

    /// An incomplete pair must fail verification. Only two missing objects mean nothing was published.
    pub(crate) fn get(store: &dyn Store, name: &str) -> anyhow::Result<Option<Self>> {
        let (file, signature) = rayon::join(|| store.get(name), || store.get(&format!("{name}.sig")));
        match (file?, signature?) {
            (None, None) => Ok(None),
            (file, signature) => {
                Ok(Some(Self { file: file.unwrap_or_default(), signature: signature.unwrap_or_default() }))
            }
        }
    }

    pub(crate) fn reads_back(&self, store: &dyn Store, name: &str) -> anyhow::Result<bool> {
        Ok(Self::get(store, name)?.as_ref() == Some(self))
    }

    pub(crate) fn put(&self, store: &dyn Store, name: &str) -> anyhow::Result<()> {
        let (file, signature) = rayon::join(
            || store.put(name, self.file.clone(), "application/json"),
            || store.put(&format!("{name}.sig"), self.signature.clone(), "application/octet-stream"),
        );
        file?;
        signature
    }

    /// Keep one complete pair available for recovery while replacing the other.
    pub(crate) fn publish(&self, store: &dyn Store, name: &str) -> anyhow::Result<()> {
        self.put(store, &format!("staging/{name}"))?;
        self.activate(store, name)
    }

    pub(crate) fn activate(&self, store: &dyn Store, name: &str) -> anyhow::Result<()> {
        self.put(store, name)?;
        anyhow::ensure!(self.reads_back(store, name)?, "{name} doesn't read back as what was signed");
        Ok(())
    }
}

pub(crate) fn write(path: &Path, held: &[u8]) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    fs::write(path, held).with_context(|| format!("writing {}", path.display()))
}

pub(crate) fn write_pair(folder: &Path, name: &str, pair: &Signed) -> anyhow::Result<()> {
    write(&folder.join(name), &pair.file)?;
    write(&folder.join(format!("{name}.sig")), &pair.signature)
}

/// A file with no signature beside it has an empty one, which matches nothing.
pub(crate) fn read_pair(folder: &Path, name: &str) -> anyhow::Result<Option<Signed>> {
    let path = folder.join(name);
    if !path.try_exists()? {
        return Ok(None);
    }
    let file = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let signature = fs::read(folder.join(format!("{name}.sig"))).unwrap_or_default();
    Ok(Some(Signed { file, signature }))
}
