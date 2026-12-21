use gpui_kit::{AppContext as _, Context};
use protocol::attachment::Attachment;
use protocol::model::Seq;

use super::Transcript;
use crate::attachments::Loaded;

impl Transcript {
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
        let (hub, session) = (self.hub.clone(), self.session_id.clone());
        cx.spawn(async move |this, cx| {
            let id = attachment.id.clone();
            let (picture, round) = cx
                .background_spawn(async move {
                    let round = hub.round();
                    let read = hub.read_attachment(&session, &attachment.id).ok();
                    let picture = attachment.media_type.bitmap().zip(read);
                    (
                        picture
                            .map_or(Loaded::Unreadable, |(bitmap, bytes)| Loaded::read(bitmap, bytes).shrunk_to_draw()),
                        round,
                    )
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                // One that couldn't be read before a new connection caught up is asked for again as it's next drawn.
                if matches!(picture, Loaded::Unreadable) && t.hub.round() != round {
                    t.model.borrow_mut().pictures.remove(&id);
                } else {
                    t.model.borrow_mut().pictures.insert(id, picture);
                }
                match seq {
                    Some(seq) => t.remeasure(seq, cx),
                    None => cx.notify(),
                }
            });
        })
        .detach();
    }
}
