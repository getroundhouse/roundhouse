use client_core::marking::{Mark, Reading};
use gpui_kit::{Context, Window, WindowVisibility};

use super::view::ChatView;

pub(super) struct ChatReading {
    reading: Reading,
    app_in_front: bool,
    pub(super) behind_drawer: bool,
    hub_here: bool,
    visibility: WindowVisibility,
    _visibility: gpui_kit::Subscription,
}

impl ChatReading {
    pub(super) fn new(window: &mut Window, cx: &Context<ChatView>) -> Self {
        // The chat can stay visible while the app is inactive, for example under a system prompt.
        let visibility = cx.observe_window_visibility(window, |chat, visibility, _, cx| {
            chat.read.visibility = visibility;
            chat.show_links(visibility.is_visible(), cx);
        });
        Self {
            reading: Reading::default(),
            behind_drawer: false,
            app_in_front: window.is_window_active(),
            hub_here: true,
            visibility: window.visibility(),
            _visibility: visibility,
        }
    }
}

impl ChatView {
    pub(crate) fn behind_drawer(&mut self, behind: bool, cx: &mut Context<Self>) {
        self.read.behind_drawer = behind;
        self.showing_changed(cx);
    }

    pub(crate) fn can_reveal_drawer(&self) -> bool {
        !self.over.in_front()
    }

    pub(crate) fn set_app_in_front(&mut self, in_front: bool, cx: &mut Context<Self>) {
        if self.read.app_in_front != in_front {
            self.read.app_in_front = in_front;
            self.showing_changed(cx);
        }
    }

    pub(crate) fn set_hub_here(&mut self, here: bool, cx: &mut Context<Self>) {
        if self.read.hub_here != here {
            self.read.hub_here = here;
            self.read_showing(cx);
        }
    }

    /// Call after anything that changes which chat shows, what it holds, what's over it, or whether the app's in front.
    pub(super) fn showing_changed(&mut self, cx: &mut Context<Self>) {
        self.show_links(self.read.visibility.is_visible(), cx);
        self.read_showing(cx);
        self.dictation_follows_the_composer(cx);
    }

    fn read_showing(&mut self, cx: &mut Context<Self>) {
        let in_front = self.read.app_in_front && !self.read.behind_drawer && !self.over.in_front();
        let showing = self.shown.as_ref().filter(|_| in_front).map(|shown| shown.session.clone());
        // Without a hub nothing is read, and a chat gone from in front meanwhile is read again once it's back.
        if !self.read.hub_here {
            self.read.reading.forget_unless(showing.as_ref().map(|session| &session.id));
            return;
        }
        if !self.read.reading.read(showing.as_ref()) {
            return;
        }
        let Some(session) = showing else { return };
        let marking = Mark::Read.chat(&self.hub, &session);
        cx.spawn(async move |this, cx| {
            if let Err(e) = marking.recv().await {
                let said = Mark::Read.couldnt_mark_the_chat(&e);
                let _ = this.update(cx, |chat, cx| chat.say(&said, cx));
            }
        })
        .detach();
    }
}
