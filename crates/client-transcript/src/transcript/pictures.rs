use client_ui::attached;
use gpui_kit::component::attachment::AttachmentGroup;
use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use protocol::attachment::Attachment;
use protocol::model::Seq;

use super::Transcript;
use crate::attachments::{Loaded, carried, fetch_missing};

impl Transcript {
    /// Reuse this chat's pictures when an edited prompt goes from the queue into the transcript.
    pub fn queued_files(
        this: &Entity<Self>,
        files: &[Attachment],
        window: &Window,
        cx: &mut App,
    ) -> Option<AttachmentGroup> {
        let model = this.read(cx).model.clone();
        let items = carried(&model.borrow(), files);
        fetch_missing(&model, &this.downgrade(), None, &items, cx);
        let model = model.borrow();
        attached::queued_files(
            files,
            |id| {
                let Loaded::Ready(picture) = model.pictures.get(id)? else { return None };
                Some((picture.image.inline(), picture.size))
            },
            window,
            cx,
        )
    }

    /// Swaps in a smaller copy to draw of a picture that's here already and too big to draw as one picture, once it's
    /// decoded, which takes a while. Until then it draws nothing.
    pub(crate) fn shrink_to_draw(id: protocol::model::AttachmentId, picture: Loaded, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picture = cx.background_spawn(async move { picture.shrunk_to_draw() }).await;
            let _ = this.update(cx, |t, cx| {
                t.model.borrow_mut().pictures.insert(id, picture);
                t.list.all_out_of_date();
                cx.notify();
            });
        })
        .detach();
    }

    /// Its shape can change the row's height: one a tool sent back is as tall as its shape makes it, and a prompt's can
    /// take the next one onto another line.
    pub(crate) fn load_picture(&mut self, seq: Option<Seq>, attachment: Attachment, cx: &mut Context<Self>) {
        let id = attachment.id;
        let round = self.hub.round();
        let read = self.hub.start_reading_attachment(self.session_id.clone(), id.clone());
        cx.spawn(async move |this, cx| {
            let picture = match (attachment.media_type.bitmap(), read.recv().await) {
                (Some(bitmap), Ok(bytes)) => {
                    cx.background_spawn(async move { Loaded::read(bitmap, bytes).shrunk_to_draw() }).await
                }
                _ => Loaded::Unreadable,
            };
            let _ = this.update(cx, |t, cx| {
                // One that couldn't be read before a new connection caught up is asked for again as it's next drawn.
                if matches!(picture, Loaded::Unreadable) && t.hub.round() != round {
                    t.model.borrow_mut().pictures.remove(&id);
                } else {
                    t.model.borrow_mut().pictures.insert(id, picture);
                }
                if let Some(seq) = seq {
                    t.remeasure(seq, cx);
                } else {
                    // The queue may have sent the prompt while its image was on the way.
                    t.list.all_out_of_date();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
