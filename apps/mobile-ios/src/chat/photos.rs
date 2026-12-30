use client_core::FileToSend;
#[cfg(not(target_os = "ios"))]
use gpui_kit::Task;
use gpui_kit::{App, Context, Image};
use protocol::attachment::MediaType;
use protocol::prompt::PromptProblem;

use super::view::ChatView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoSource {
    Camera,
    Library,
}

type Picked = Result<Vec<Image>, &'static str>;

impl ChatView {
    pub(super) fn pick_photos(&mut self, source: PhotoSource, cx: &mut Context<Self>) {
        let limit = self.space_for_files();
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.draft.is_some() && shown.picking_photos.is_none())
        else {
            return;
        };
        if limit == 0 {
            self.say(&PromptProblem::TooManyFiles.to_string(), cx);
            return;
        }
        let picking = pick(source, limit, cx);
        // The chat owns the request. Switching chats cancels it, so no late result enters another draft.
        shown.picking_photos = Some(cx.spawn(async move |this, cx| {
            let picked = picking.await;
            let _ = this.update(cx, |view, cx| {
                let Some(shown) = &mut view.shown else { return };
                shown.picking_photos = None;
                cx.notify();
                match picked {
                    Ok(images) => {
                        let files = images.into_iter().map(|image| {
                            let name = format!("Photo.{}", image.format.extension());
                            FileToSend::checked(&name, MediaType::sniff(&image.bytes), image.bytes)
                        });
                        view.attach(files, cx);
                    }
                    Err(message) => view.say(message, cx),
                }
            });
        }));
        cx.notify();
    }
}

#[cfg(target_os = "ios")]
fn pick(source: PhotoSource, limit: usize, _: &mut App) -> impl Future<Output = Picked> + use<> {
    super::photo_picker::pick(source, limit)
}

/// The Mac draws the phone's screens but has no `UIKit` picker.
#[cfg(all(not(target_os = "ios"), not(feature = "testing")))]
fn pick(_: PhotoSource, _: usize, _: &mut App) -> Task<Picked> {
    Task::ready(Err("Photos are available on iPhone and iPad."))
}

#[cfg(all(not(target_os = "ios"), feature = "testing"))]
struct Picker(Box<dyn Fn(PhotoSource, usize) -> Task<Picked>>);

#[cfg(all(not(target_os = "ios"), feature = "testing"))]
impl gpui_kit::Global for Picker {}

#[cfg(all(not(target_os = "ios"), feature = "testing"))]
pub fn supply_photos(cx: &mut App, pick: impl Fn(PhotoSource, usize) -> Task<Picked> + 'static) {
    cx.set_global(Picker(Box::new(pick)));
}

#[cfg(all(not(target_os = "ios"), feature = "testing"))]
fn pick(source: PhotoSource, limit: usize, cx: &mut App) -> Task<Picked> {
    cx.global::<Picker>().0(source, limit)
}
