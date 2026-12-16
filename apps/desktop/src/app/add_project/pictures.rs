use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use fetching::Fetcher;
use gpui_kit::{AppContext as _, Context, Image, ImageFormat};

use super::Adding;
use super::rows::Row;

/// Only the rows in view ask. An entry without an image is either loading or failed, so even a long list
/// of repositories with the same owner makes just one request while this dialog is open.
#[derive(Default)]
pub(super) struct Pictures(HashMap<String, Option<Arc<Image>>>);

impl Adding {
    pub(super) fn picture(&mut self, row: &Row, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        if !row.linked || row.made {
            return None;
        }
        let (owner, _) = row.name.split_once('/')?;
        let url = self.records.github_owner_picture(owner)?;
        if let Some(picture) = self.pictures.0.get(url) {
            return picture.clone();
        }
        let url = url.to_owned();
        self.pictures.0.insert(url.clone(), None);
        let address = url.clone();
        let request = cx.background_spawn(async move { fetch(&address) });
        cx.spawn(async move |this, cx| {
            if let Some(picture) = request.await {
                let _ = this.update(cx, |this, cx| {
                    this.pictures.0.insert(url, Some(picture));
                    cx.notify();
                });
            }
        })
        .detach();
        None
    }
}

fn fetch(url: &str) -> Option<Arc<Image>> {
    let bytes = Fetcher::new(Duration::from_secs(5)).bytes(url, 256 * 1024).ok()?;
    let reader = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format().ok()?;
    let format = match reader.format()? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        _ => return None,
    };
    let (w, h) = reader.into_dimensions().ok()?;
    (w <= 512 && h <= 512).then(|| Arc::new(Image::from_bytes(format, bytes)))
}
