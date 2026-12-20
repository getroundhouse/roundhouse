use client_core::follows::{APART, Detail, NewsWords, Subject};
use client_ui::LiveChip;
use client_ui::references::{self, PullRequestChip};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Escape;
use gpui_kit::component::{Icon, Size, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Typeset as _};
use protocol::model::{FollowNews, Proposal, PullRequestNumber, QueuedCompaction, QueuedPrompt, RevisionNumber};
use protocol::prompt::{ModelSelection, PromptFrom};
use protocol::short_text::one_line;

use super::Editing;
use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// Room for a file's usual name, so a long one doesn't crowd out the prompt's text.
const CARRIED_MOST_WIDTH: f32 = 180.0;

#[derive(Clone, Copy)]
enum Row {
    /// It's on the session's record. Sending it while the agent works steers the agent with it.
    Queued { working: bool },
    /// It isn't on the record yet.
    Pending,
}

impl WorkspacePane {
    /// The chat's queue: what's on its record, then what's been queued from here that the hub hasn't answered for yet.
    /// A held queue says so.
    pub(in crate::workspace_pane) fn queue_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        let pending = self.linked.queueing(session);
        if session.queued.is_empty() && pending.is_empty() {
            return None;
        }
        let queued = Row::Queued { working: session.status.in_turn() };
        let editing = self.queue_edit.as_ref().filter(|edit| edit.session_id == session.id);
        let mut rows = Vec::with_capacity(session.queued.len() + pending.len());
        for prompt in &session.queued {
            if let Some(edit) = editing.filter(|edit| edit.was.client_msg_id == prompt.client_msg_id) {
                let label = self.queue_label(prompt, window, cx);
                rows.push(editing_row(edit, label, &self.composer_references.links, window, cx));
                if edit.field.dictation.read(cx).has_live_words() {
                    // A row taller than the queue scrolls to its top. Follow its lower edge, even with prompts below.
                    self.queue_scroll.scroll_to_item(rows.len());
                    rows.push(div().h_0().into_any_element());
                }
            } else {
                rows.push(self.queued_row(prompt, queued, window, cx));
            }
        }
        rows.extend(pending.iter().map(|prompt| self.queued_row(prompt, Row::Pending, window, cx)));
        Some(client_ui::queued_prompts(rows, session.queue_held, &self.queue_scroll, window, cx))
    }

    /// A pending prompt is faint and keeps its row once the hub has it. The person can edit prompts
    /// they wrote or another chat's agent wrote.
    fn queued_row(&self, prompt: &QueuedPrompt, row: Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = &prompt.client_msg_id;
        let group = SharedString::from(format!("queued-{id}"));
        let colors = look::colors(cx);
        // Muted, so they don't compete with the prompt's text.
        let (text, muted, lit) = match row {
            Row::Queued { .. } => (colors.text, colors.text_muted, colors.inset),
            Row::Pending => (colors.text_faint, colors.text_muted, colors.pane),
        };
        let changed = self.session().is_some_and(|s| {
            s.status.in_turn()
                && prompt.prompt.selection.as_deref().is_some_and(|pick| pick != &ModelSelection::execution(s))
        });
        client_ui::queued_prompt_row()
            .id(ElementId::Name(group.clone()))
            .group(group.clone())
            .hover(move |style| style.bg(lit))
            .child(self.queued_content(prompt, text, muted, window, cx))
            .child(queued_buttons(prompt, row, prompt.from.is_written(), changed, group, cx))
            .children(self.queue_label(prompt, window, cx))
            .test_support()
            .into_any_element()
    }

    fn queue_label(
        &self,
        prompt: &QueuedPrompt,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + Styled + use<>> {
        let choice = prompt.prompt.selection.as_deref()?;
        let label = self.queued_model(choice);
        let title = label.title();
        Some(
            label
                .queued(window, cx)
                .id(ElementId::Name(format!("queued-model-{}", prompt.client_msg_id).into()))
                .aria_label(title)
                .test_support()
                .max_w(gpui_kit::relative(0.45)),
        )
    }

    fn queued_content(
        &self,
        prompt: &QueuedPrompt,
        text: Hsla,
        muted: Hsla,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = &prompt.client_msg_id;
        let records = self.shown.all();
        let linked = |chip: &LiveChip| {
            let pane = cx.weak_entity();
            chip.chip(ElementId::Name(format!("queued-link/{id}").into()), move |target, cx| {
                let _ = pane.update(cx, |_, cx| cx.emit(PaneEvent::GoTo(target)));
            })
            .gives_way()
        };
        match &prompt.from {
            PromptFrom::QuestionReply { reply, .. } => {
                let by = reply.by.as_ref().and_then(|chat| LiveChip::of_chat(records, chat));
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(look::Space::Small)
                    .typeset(look::Type::Body, window)
                    .child(
                        Icon::new(IconName::MessageCircleQuestionMark)
                            .sized(look::IconSize::Regular, window)
                            .text_color(muted),
                    )
                    .child("Answered")
                    .children(by.as_ref().map(linked))
                    .into_any_element()
            }
            PromptFrom::ProposalResponse { proposal, revision, by } => {
                let record = self
                    .session()
                    .and_then(|session| records.proposals(&session.id).iter().find(|p| &p.id == proposal));
                let chip = by.as_ref().and_then(|chat| LiveChip::of_subject(records, &Subject::Chat(chat.clone())));
                answer_line(record.map(AsRef::as_ref), *revision, chip.as_ref().map(linked), text, muted, window)
                    .into_any_element()
            }
            PromptFrom::Follow { news, .. } if let Some(words) = client_core::follows::words(news) => {
                let chip = |number: PullRequestNumber| {
                    let name = format!("#{}/queued/{id}", number.get());
                    references::pull_request(number, name, &self.composer_references, ())
                };
                let target = LiveChip::of_subject(records, &words.subject);
                news_line(news, words, chip, target.as_ref().map(linked), text, muted, window).into_any_element()
            }
            PromptFrom::Session { session } if let Some(chip) = LiveChip::of_chat(records, session) => {
                sent_line(prompt, linked(&chip), text, muted, window).into_any_element()
            }
            PromptFrom::Person
            | PromptFrom::FreshContext
            | PromptFrom::Follow { .. }
            | PromptFrom::Session { .. }
            | PromptFrom::Unknown => match &prompt.compaction {
                Some(compaction) => compaction_line(compaction, text, muted, window).into_any_element(),
                None => queued_line(prompt, text, muted, window).into_any_element(),
            },
        }
    }
}

/// Hidden rather than left out, so the row keeps its height when they show.
fn queued_buttons(
    prompt: &QueuedPrompt,
    row: Row,
    written: bool,
    changed: bool,
    group: SharedString,
    cx: &mut Context<WorkspacePane>,
) -> impl IntoElement {
    let id = &prompt.client_msg_id;
    let button = |name: &str, icon: IconName, tooltip: &'static str| {
        look::icon_button(
            ElementId::Name(format!("{name}-queued-{id}").into()),
            look::ButtonKind::Quiet,
            look::ControlSize::Small,
            icon,
        )
        .tooltip(tooltip)
    };
    let (edit, remove) = (button("edit", IconName::Pencil, "Edit"), button("remove", IconName::Trash, "Remove"));
    let buttons = h_flex().flex_none().gap(look::Space::XSmall).invisible();
    let Row::Queued { working } = row else {
        return buttons.when(written, |b| b.child(edit)).child(remove).child(button(
            "send",
            IconName::ArrowUp,
            "Send now",
        ));
    };
    let (to_edit, to_remove, to_send) = (prompt.clone(), id.clone(), id.clone());
    let edit = edit.on_click(cx.listener(move |t, _, window, cx| t.edit_queued(&to_edit, window, cx)));
    let remove = remove.on_click(cx.listener(move |t, _, _, cx| t.unqueue(to_remove.clone(), cx)));
    let hint = if changed {
        "This model choice needs a new turn"
    } else if working {
        "Steer"
    } else {
        "Send now"
    };
    let send = button("send", IconName::ArrowUp, hint)
        .off(changed)
        .on_click(cx.listener(move |t, _, _, cx| t.send_queued_now(to_send.clone(), cx)));
    buttons.group_hover(group, Styled::visible).when(written, |b| b.child(edit)).child(remove).child(send)
}

/// Says a queued answer to a proposal as its line in the chat will once it's sent, or says only that it answers a
/// proposal until the proposal's record has come.
fn answer_line(
    proposal: Option<&Proposal>,
    revision: RevisionNumber,
    by: Option<look::Chip>,
    text: Hsla,
    muted: Hsla,
    window: &Window,
) -> impl IntoElement {
    let client_transcript::ProposalResponseLine { verb, title, said } =
        client_transcript::proposal_response_line(proposal, revision);
    let title = title.map(|title| look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, title));
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(
            Icon::new(client_transcript::PROPOSAL_ICON)
                .sized(look::IconSize::Regular, window)
                .flex_none()
                .text_color(muted),
        )
        .child(div().flex_none().text_color(text).child(verb))
        .children(title)
        .child(div().min_w_0().truncate().text_color(muted).child(said))
        .when_some(by, |row, chip| {
            row.child(div().flex_none().text_color(muted).child(format!("{APART}by"))).child(chip)
        })
}

/// Says news of a follow as its line in the chat will once it's sent, with each pull request's `chip`.
fn news_line(
    news: &FollowNews,
    words: NewsWords,
    chip: impl Fn(PullRequestNumber) -> PullRequestChip<()>,
    target: Option<look::Chip>,
    text: Hsla,
    muted: Hsla,
    window: &Window,
) -> impl IntoElement {
    let NewsWords { title, subject, detail } = words;
    let pull_requests = match subject {
        Subject::PullRequests(numbers) => numbers,
        Subject::Chat(_) | Subject::Workspace(_) | Subject::Gone(_) => Vec::new(),
    };
    let after = detail.map(|detail| match detail {
        Detail::Summary(words) => words,
        Detail::Reason(reason) => format!("{APART}{reason}"),
    });
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(
            Icon::new(client_transcript::follow_news_icon(news))
                .sized(look::IconSize::Regular, window)
                .flex_none()
                .text_color(muted),
        )
        .child(div().flex_none().text_color(text).child(title))
        .children(pull_requests.into_iter().map(chip))
        .children(target)
        .children(after.map(|after| div().min_w_0().truncate().text_color(muted).child(after)))
}

/// Drawn as a queued answer to a proposal is, with the mark the chat's compaction rule has.
fn compaction_line(compaction: &QueuedCompaction, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let keeping = compaction.keeping.as_ref().map(|keeping| format!("\u{201C}{keeping}\u{201D}"));
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(
            Icon::new(client_transcript::COMPACTION_ICON)
                .sized(look::IconSize::Regular, window)
                .flex_none()
                .text_color(muted),
        )
        .child(div().flex_none().text_color(text).child("Compact"))
        .children(keeping.map(|keeping| div().min_w_0().truncate().text_color(muted).child(keeping)))
}

/// What it carries still shows beside it, since a change keeps that.
fn editing_row(
    editing: &Editing,
    label: Option<impl IntoElement + Styled>,
    links: &references::Links<()>,
    window: &Window,
    cx: &mut Context<WorkspacePane>,
) -> AnyElement {
    let muted = look::colors(cx).text_muted;
    // Keep the file and model beside the first line as the editor grows.
    let first_line = look::RowSize::Regular.height(window);
    let area = editing.field.writing_area(links, Size::Medium, None, std::convert::identity, window, cx);
    client_ui::queued_prompt_row()
        .relative()
        .id(ElementId::Name(format!("queued-editing-{}", editing.was.client_msg_id).into()))
        .test_support()
        .items_start()
        .pl(look::Space::XSmall)
        .on_action(cx.listener(|t, _: &Escape, window, cx| t.cancel_edit(window, cx)))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(look::Space::Small)
                .child(div().flex_1().min_w_0().child(area))
                .children(carried(&editing.was, 1.0 / 3.0, muted, window).map(|file| file.h(first_line))),
        )
        .children(label.map(|label| label.h(first_line)))
        .child(editing.field.dictation.read(cx).edge())
        .into_any_element()
}

/// Says a prompt another chat's agent wrote as its bubble in the chat will once it's sent: From, that chat's `chip`,
/// which gives way to a long title as in the bubble, then its line. One whose chat this client doesn't hold is said as
/// the person's.
fn sent_line(prompt: &QueuedPrompt, chip: look::Chip, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let line = one_line(&prompt.prompt.text, usize::MAX);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(div().flex_none().text_color(muted).child("From"))
        .child(chip)
        .when(!line.is_empty(), |row| row.child(div().min_w_0().text_color(text).truncate().child(line)))
        .children(carried(prompt, 0.5, muted, window))
}

/// Edit shows all of it. A prompt of only files has no line.
fn queued_line(prompt: &QueuedPrompt, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let line = one_line(&prompt.prompt.text, usize::MAX);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .when(!line.is_empty(), |row| {
            row.child(div().min_w_0().typeset(look::Type::Body, window).text_color(text).truncate().child(line))
        })
        .children(carried(prompt, 0.5, muted, window))
}

/// The file keeps a share of the prompt's width. Leave more room for text while editing so it can wrap.
fn carried(prompt: &QueuedPrompt, max_share: f32, muted: Hsla, window: &Window) -> Option<Div> {
    let label = match prompt.prompt.files.as_slice() {
        [] => return None,
        [only] => only.name.clone(),
        several => format!("{} files", several.len()),
    };
    Some(
        h_flex().flex_none().min_w_0().max_w(gpui_kit::relative(max_share)).child(
            h_flex()
                .id(ElementId::Name(format!("queued-files-{}", prompt.client_msg_id).into()))
                .test_support()
                .min_w_0()
                .max_w(px(CARRIED_MOST_WIDTH))
                .gap(look::Space::XSmall)
                .items_center()
                .typeset(look::Type::Body, window)
                .text_color(muted)
                .child(Icon::new(IconName::File).sized(look::IconSize::Regular, window).flex_none())
                .child(div().min_w_0().truncate().child(label)),
        ),
    )
}
