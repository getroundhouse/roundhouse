//! Question cards with the transcript's Markdown and sample link destinations.

use std::sync::Arc;

use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, ElementId, ImageSource, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use look::on_boards::Undecided;
use look::{
    Chip, ChipKind, ChipSize, GithubState, IssueState, ProposalStands, PullRequestState, Signal, Space, Typeset as _,
    Work,
};
use protocol::link::Link;

use super::questions::unanswered;
use crate::FileLinks;
use crate::file_links::DrawsFileChips;
use crate::references::{Local, Named, REFERENCE};
use crate::selection::Selection;
use crate::texts::{Draws, Extensions, TextAt, Texts, Written};

#[derive(Clone, Copy)]
pub enum QuestionMarkdown {
    Paragraph,
    List,
    Command,
    Table,
    WideTable,
}

pub fn markdown_question(id: &str, example: QuestionMarkdown) -> Undecided {
    let id = ElementId::Name(id.to_owned().into());
    Undecided::new(move |window, cx| {
        let (title, choices, context) = example.content();
        let several = matches!(example, QuestionMarkdown::Table | QuestionMarkdown::WideTable);
        window.with_id(id.clone(), |window| {
            let mut card = unanswered(title, choices, several, window, cx);
            let context = div().text_color(look::colors(cx).text_muted).child(markdown(context, cx));
            card.body = v_flex().gap(Space::Medium).child(context).child(card.body);
            div().id(id).child(card).into_any_element()
        })
    })
}

type QuestionContent = (&'static str, &'static [(&'static str, &'static str)], &'static str);

impl QuestionMarkdown {
    fn content(self) -> QuestionContent {
        use QuestionMarkdown::{Command, List, Paragraph, Table, WideTable};

        match self {
            Paragraph => (
                "Which stations should get the preview?",
                &[
                    ("Central only", "Start with one station on the morning shift."),
                    ("All stations", "Invite every dispatcher to try it."),
                ],
                "[Preview rollout](roundhouse://proposal/preview) approved a preview with **no timetable changes**. \
                 [#42](https://github.com/example/switchyard/pull/42) adds the `--dry-run` flag.",
            ),
            List => (
                "Is the preview ready to share?",
                &[
                    ("Wait for the retry fix", "Send it once the overnight check passes."),
                    ("Share it now", "Mention the retry in the dispatch note."),
                ],
                "I checked [the workspace](roundhouse://workspace/checks) against the [dispatch guide](https://example.com/dispatch/preview).\n\n\
                 - **Passed** · The [schedule checks](checks/schedule.rs:18) agree with the live timetable.\n\
                 - **Open** · [#18](https://github.com/example/switchyard/issues/18) can still affect the overnight run.",
            ),
            Command => (
                "Which timetable should the dry run use?",
                &[
                    ("The saved snapshot", "Use the same inputs as yesterday's check."),
                    ("The live timetable", "Use the latest arrivals and departures."),
                ],
                "### Proposed command\n\n\
                 The [Preview rollout](roundhouse://proposal/preview) calls for one run on the saved snapshot.\n\n\
                 ```sh\n\
                 switchyard check --station central --dry-run\n\
                 ```\n\n\
                 > Keep the report with the dispatch handover.",
            ),
            Table => (
                "Which checks should run before we share it?",
                &[
                    ("Replay the shift change", "Check how the overnight run handles a delay."),
                    ("Run the quick check", "Compare the preview with the live timetable."),
                ],
                "Both checks are available in [#42](https://github.com/example/switchyard/pull/42).\n\n\
                 | Check | Time | Covers |\n\
                 | --- | ---: | --- |\n\
                 | `preview` | 20 sec | [Schedule matching](checks/schedule.rs:18) |\n\
                 | `replay` | 3 min | Shift changes |\n\n\
                 The quick check alone leaves [#18](https://github.com/example/switchyard/issues/18) open. Both checks can start once [#42](https://github.com/example/switchyard/pull/42) merges.",
            ),
            WideTable => (
                "Which checks should run again?",
                &[
                    ("Replay the shift change", "Try the delayed route with the new timetable."),
                    ("Run the quick check", "Check the new arrivals against the live timetable."),
                ],
                "The overnight run used yesterday's timetable.\n\n\
                 | Check | Covers | Last run | Time |\n\
                 | --- | --- | --- | ---: |\n\
                 | `preview` | [Schedule matching](checks/schedule.rs:18) | Passed | 20 sec |\n\
                 | `replay` | Delays during shift changes | Failed | 3 min |",
            ),
        }
    }
}

fn markdown(source: &str, cx: &mut App) -> gpui_kit::AnyElement {
    let texts = Texts::new(|_, _| {});
    let mut selection = Selection::new(texts.clone(), cx.focus_handle());
    selection.file_links = Some(FileLinks::new(|_, _, _| {}));
    let at = TextAt::on_page(0);
    let written = Written::unfound(at, "question-markdown".into(), source);
    let files = DrawsFileChips { files: None };
    let plugins = MarkdownExtensions::default().footnotes_in_place().plugin(SampleReferences).plugin(files);
    let resolver = Box::new(|_: &_| ImageSource::Custom(Arc::new(|_: &mut Window, _: &mut App| None)));
    texts.drawing(at.of, || texts.draw(&selection, &written, Draws::Agent(Extensions { plugins, resolver })))
}

struct SampleReferences;

impl MarkdownPlugin for SampleReferences {
    fn name(&self) -> &str {
        REFERENCE
    }

    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        _: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let size = ChipSize::Small;
        let chip = if let Some(local) = node.data::<Local>() {
            match local.link.as_ref()? {
                Link::Proposal(_) => look::proposal_chip(ProposalStands::Answered, "Preview rollout"),
                Link::Workspace(_) => {
                    look::chip(ChipKind::WorkspaceOrChat, size, "Validation").doing(Signal::Idle, Work::Open)
                }
                Link::Project(_) | Link::Chat(_) => return None,
            }
        } else {
            github_chip(node.data::<Named>()?)?
        };
        Some(InlineElement::new(div().apart_from_its_text().child(chip)).with_baseline(size.baseline(window, cx)))
    }
}

fn github_chip(named: &Named) -> Option<Chip> {
    let (kind, state, title): (_, GithubState, _) = match named.ask.number.get() {
        42 => (ChipKind::PullRequest, PullRequestState::Open.into(), "Add timetable dry run"),
        18 => (ChipKind::Issue, IssueState::Open.into(), "Retry a delayed route"),
        _ => return None,
    };
    let chip = look::chip(kind, ChipSize::Small, format!("#{}", named.ask.number.get())).state(state);
    Some(if named.first { chip.title(title) } else { chip })
}
