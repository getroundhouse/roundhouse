use ::diagnostics::{Entry, Fact};
use gpui_kit::{App, Div, Window};
use protocol::capability::settings::{Effort, Speed};
use protocol::event::titles::{ChatTitleCheck, Check, Outcome, Reason, TitleContext, Transition, WorkspaceTitleCheck};
use protocol::model::{AgentKind, ModelName, RunId, Seq, Title, TitleSource};
use protocol::prompt::ModelSelection;

use super::row::DiagnosticRow;
use super::titles::TitleCheck;

#[derive(Clone, Copy)]
pub enum TitleExample {
    Initial,
    SuppliedChat,
    SuppliedWorkspace,
    Kept,
    KeptOpen,
    Changed,
    Problems,
    #[cfg(any(feature = "testing", test))]
    First,
    #[cfg(any(feature = "testing", test))]
    Long,
    #[cfg(any(feature = "testing", test))]
    Skipped,
}

impl TitleExample {
    pub(crate) fn rows(self, window: &Window, cx: &App) -> Vec<Div> {
        let draw = |seq, time, run, check: TitleCheck<'_>, open| {
            let fact = match check {
                TitleCheck::Chat(chat) => Fact::from(chat),
                TitleCheck::Workspace(workspace) => Fact::from(workspace),
            };
            let (hour, minute, second): (i64, i64, i64) = time;
            let at = ((hour * 60 + minute) * 60 + second) * 1000;
            let entry = Entry::new(Seq::new(seq), run, at, fact);
            let row = DiagnosticRow { chat: &"example".into(), entry: &entry, agent: Some("Codex"), open };
            row.draw(Some(check), |_| {}, window, cx)
        };
        let run = Some(RunId::new(7));
        match self {
            Self::SuppliedChat | Self::SuppliedWorkspace => {
                let workspace = matches!(self, Self::SuppliedWorkspace);
                let Some(title) = Title::tidied("Migration tests") else { return Vec::new() };
                let chat = ChatTitleCheck::supplied(AgentKind::Codex, title, workspace);
                vec![draw(2, (9, 5, 14), None, TitleCheck::Chat(&chat), true)]
            }
            Self::Initial => vec![draw(5, (9, 5, 14), None, TitleCheck::Chat(&initial()), true)],
            Self::Kept | Self::KeptOpen => {
                let open = matches!(self, Self::KeptOpen);
                vec![draw(482, (10, 14, 23), run, TitleCheck::Chat(&kept()), open)]
            }
            Self::Changed => vec![
                draw(516, (10, 27, 11), run, TitleCheck::Chat(&changed()), true),
                draw(517, (10, 27, 27), None, TitleCheck::Workspace(&changed_workspace()), true),
            ],
            Self::Problems => [
                (868, (11, 1, 8), Outcome::Skipped, Reason::Manual),
                (874, (11, 3, 27), Outcome::Skipped, Reason::NoModel),
                (880, (11, 6, 11), Outcome::Superseded, Reason::NewPrompt),
                (886, (11, 9, 44), Outcome::Failed, Reason::TimedOut),
                (892, (11, 14, 29), Outcome::Failed, Reason::InvalidReply),
            ]
            .map(|(seq, time, outcome, reason)| {
                let chat = stopped(seq, outcome, reason);
                draw(seq, time, Some(RunId::new(8)), TitleCheck::Chat(&chat), reason == Reason::InvalidReply)
            })
            .into(),
            #[cfg(any(feature = "testing", test))]
            Self::First => vec![draw(13, (9, 5, 14), Some(RunId::new(1)), TitleCheck::Chat(&first()), true)],
            #[cfg(any(feature = "testing", test))]
            Self::Long => vec![draw(482, (10, 14, 23), run, TitleCheck::Chat(&long()), true)],
            #[cfg(any(feature = "testing", test))]
            Self::Skipped => {
                let chat = stopped(868, Outcome::Skipped, Reason::Manual);
                vec![
                    draw(868, (11, 1, 8), Some(RunId::new(8)), TitleCheck::Chat(&chat), true),
                    draw(875, (11, 3, 42), None, TitleCheck::Workspace(&skipped_workspace()), true),
                ]
            }
        }
    }
}

fn check(outcome: Outcome, duration_ms: u64) -> Check {
    let selection = ModelSelection {
        agent: AgentKind::Codex,
        model: ModelName::named("gpt-6-luna"),
        effort: Effort::Low,
        speed: Speed::Standard,
    };
    Check { outcome, reason: None, selection: Some(selection), duration_ms }
}

fn initial() -> ChatTitleCheck {
    let responsibility = Some("Find out why sign-in emails arrive late.".to_owned());
    ChatTitleCheck {
        check: check(Outcome::Changed, 840),
        workspace_named: true,
        issue_headline_included: true,
        proposed_title: Title::from_first_line("Sign-in email delays"),
        context: Some(TitleContext { goal: responsibility.clone(), responsibility, ..TitleContext::default() }),
        ..ChatTitleCheck::new(AgentKind::Codex, TitleSource::FirstLine, None)
    }
}

fn kept() -> ChatTitleCheck {
    ChatTitleCheck {
        check: check(Outcome::Kept, 840),
        input_turn_seqs: [398, 417, 438, 454, 481].map(Seq::new).into(),
        prior_summary_seq: Some(Seq::new(455)),
        previous_title: Title::from_first_line("Sign-in links"),
        transition: Some(Transition::Same),
        context: Some(TitleContext {
            responsibility: Some("Make sign-in links reliable.".into()),
            goal: Some("Keep a sign-in link valid until it expires.".into()),
            focus: Some("Test expired links".into()),
            earlier_goals: vec!["Add email sign-in.".into()],
        }),
        ..ChatTitleCheck::new(AgentKind::Codex, TitleSource::Generated, Some(Seq::new(481)))
    }
}

fn changed() -> ChatTitleCheck {
    ChatTitleCheck {
        check: check(Outcome::Changed, 1100),
        turn_seq: Some(Seq::new(515)),
        input_turn_seqs: [417, 438, 454, 481, 515].map(Seq::new).into(),
        prior_summary_seq: Some(Seq::new(482)),
        proposed_title: Title::from_first_line("CSV export"),
        transition: Some(Transition::New),
        context: Some(TitleContext {
            responsibility: Some("Support CSV exports.".into()),
            goal: Some("Support CSV exports.".into()),
            focus: Some("Quote fields that contain commas".into()),
            earlier_goals: vec!["Make sign-in links reliable.".into()],
        }),
        ..kept()
    }
}

fn changed_workspace() -> WorkspaceTitleCheck {
    WorkspaceTitleCheck { check: check(Outcome::Changed, 920), changed_titles: 2, chats: Some(3), summaries: Some(2) }
}

fn stopped(seq: u64, outcome: Outcome, reason: Reason) -> ChatTitleCheck {
    let end = Seq::new(seq - 1);
    let source = if reason == Reason::Manual { TitleSource::ByHand } else { TitleSource::Generated };
    let sent = outcome != Outcome::Skipped;
    let mut check = check(outcome, if sent { 1200 } else { 0 });
    check.reason = Some(reason);
    if !sent {
        check.selection = None;
    }
    ChatTitleCheck {
        check,
        input_turn_seqs: if sent { vec![end] } else { vec![] },
        prior_summary_seq: sent.then_some(Seq::new(865)),
        ..ChatTitleCheck::new(AgentKind::Codex, source, Some(end))
    }
}

#[cfg(any(feature = "testing", test))]
fn first() -> ChatTitleCheck {
    ChatTitleCheck {
        turn_seq: Some(Seq::new(12)),
        input_turn_seqs: vec![Seq::new(12)],
        prior_summary_seq: None,
        previous_title: Title::from_first_line("Can you add a CSV export?"),
        previous_source: TitleSource::FirstLine,
        context: Some(TitleContext {
            responsibility: Some("Support CSV exports.".into()),
            goal: Some("Support CSV exports.".into()),
            ..TitleContext::default()
        }),
        ..changed()
    }
}

#[cfg(any(feature = "testing", test))]
fn long() -> ChatTitleCheck {
    ChatTitleCheck {
        previous_title: Title::from_first_line("Workspace member invitations and email sign-in"),
        transition: Some(Transition::Resume1),
        context: Some(TitleContext {
            responsibility: Some("Keep sign-in links working for everyone invited to a shared workspace.".into()),
            goal: Some("Let people request a fresh sign-in link when their invitation has expired.".into()),
            focus: Some("Check that a second invitation makes the first link unusable.".into()),
            earlier_goals: vec![
                "Export a list of the people who have accepted their invitations.".into(),
                "Show outstanding invitations on the workspace settings page.".into(),
            ],
        }),
        ..kept()
    }
}

#[cfg(any(feature = "testing", test))]
fn skipped_workspace() -> WorkspaceTitleCheck {
    WorkspaceTitleCheck {
        check: Check { outcome: Outcome::Skipped, reason: Some(Reason::NoModel), selection: None, duration_ms: 0 },
        changed_titles: 1,
        chats: None,
        summaries: None,
    }
}
