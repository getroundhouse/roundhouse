//! Keep each address as written for the client, but ask the worker for each decoded path only once.

use std::collections::{HashMap, HashSet};

use protocol::attachment::NewAttachment;
use protocol::client::ApiError;
use protocol::event::LinkedImage;
use protocol::model::Proposed;
use protocol::worker::ToolFileKind;

use super::super::Caller;

pub(super) async fn collect(
    caller: &Caller<'_>,
    proposed: &Proposed,
) -> Result<(Vec<LinkedImage>, Vec<NewAttachment>), ApiError> {
    let texts: Vec<_> = proposed.markdown().filter(|text| LinkedImage::might_have(text)).map(str::to_owned).collect();
    if texts.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // Bound the text before parsing Markdown, including an agent's malformed proposal.
    proposed.check()?;
    let references = tokio::task::spawn_blocking(move || local_images(&texts))
        .await
        .map_err(|_| crate::error::internal("couldn't read the proposal's image references"))?;
    let mut seen = HashSet::new();
    let paths = references.iter().map(|(_, path)| path).filter(|path| seen.insert(*path)).cloned().collect();
    let files = caller.files(ToolFileKind::AvailableMedia, paths).await?;
    let by_path: HashMap<_, _> = files.iter().map(|file| (&file.path, &file.contents.attachment)).collect();
    let images = references
        .into_iter()
        .filter_map(|(address, path)| {
            let attachment = (*by_path.get(&path)?).clone();
            Some(LinkedImage { address, attachment })
        })
        .collect();
    Ok((images, files.into_iter().map(|file| file.contents).collect()))
}

fn local_images(texts: &[String]) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    texts
        .iter()
        .flat_map(|text| LinkedImage::addresses(text))
        .filter(|address| seen.insert(address.clone()))
        .filter_map(|address| LinkedImage::path(&address).map(|path| (address, path)))
        .collect()
}
