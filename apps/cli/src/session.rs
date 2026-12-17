use std::io::Write;

use anyhow::bail;
use client_core::{Agents, Connection, Ended, SubscriptionItem};
use protocol::capability::settings::{Effort, Settings};
use protocol::event::EventBody;
use protocol::model::{AgentDescription, AgentKind, Seq, Session, SessionId};
use protocol::prompt::PromptFrom;

use crate::args::SessionCmd;
use crate::modes::mode_name;
use crate::render;
use crate::run::{held, short};
use crate::workspace::find_workspace;

pub(crate) fn session_command(client: &Connection, command: SessionCmd) -> anyhow::Result<()> {
    match command {
        SessionCmd::New { workspace, agent, model, permission_mode, effort } => {
            let workspace = find_workspace(client, &workspace)?;
            let agents = Agents::read(client)?;
            let agent = agent.unwrap_or(agents.for_new_chat());
            let mode = match permission_mode {
                Some(name) => Some(name.among(described(&agents, agent)?)?),
                None => None,
            };
            let settings = Settings { model, mode, effort, ..Settings::default() };
            let session = client.session_create(&workspace.id, agent, settings, Some(client_core::new_request_id()))?;
            println!("{}", session.id);
        }
        SessionCmd::List { workspace } => {
            let workspace = find_workspace(client, &workspace)?;
            for session in client.session_list(&workspace.id)? {
                let closed = if session.is_open() { "" } else { "  closed" };
                let unread = if session.unread() { "  unread" } else { "" };
                let failed = if session.turn_failed() { "  turn failed" } else { "" };
                println!(
                    "{}  {:?}{closed}{unread}{failed}  {} events  {}  {}",
                    short(session.id.as_str()),
                    session.status,
                    session.last_seq,
                    options(&session),
                    session.title.as_deref().unwrap_or(""),
                );
            }
        }
        SessionCmd::Set { session, model, permission_mode, effort } => {
            let session = find_session(client, &session)?;
            let mode = match permission_mode {
                Some(name) => Some(name.among(described(&Agents::read(client)?, session.agent)?)?),
                None => None,
            };
            let session =
                client.session_configure(&session.id, Settings { model, mode, effort, ..Settings::default() })?;
            println!("{}", options(&session));
        }
        SessionCmd::Close { session } => {
            let session = find_session(client, &session)?;
            client.session_close(&session.id)?;
        }
        SessionCmd::Reopen { session } => {
            let session = find_session(client, &session)?;
            client.session_reopen(&session.id)?;
        }
        SessionCmd::Rename { session, title } => {
            let session = find_session(client, &session)?;
            let renamed = client.session_rename(&session.id, &title)?;
            println!("renamed {} to {}", short(renamed.id.as_str()), renamed.title.as_deref().unwrap_or_default());
        }
    }
    Ok(())
}

fn printer(client: &Connection, session: &SessionId, json: bool) -> anyhow::Result<Option<render::Printer>> {
    if json {
        return Ok(None);
    }
    Ok(Some(render::Printer::naming(held(client.records()?), session)))
}

pub(crate) fn print_log(client: &Connection, session: &str, from: Seq, limit: u32, raw: bool) -> anyhow::Result<()> {
    let session = find_session(client, session)?;
    let (events, _) = client.session_read(&session.id, from, limit, raw)?;
    let mut printer = printer(client, &session.id, raw)?;
    for event in events {
        if let Some(printer) = &mut printer {
            printer.event(&event);
        } else {
            println!("{}", serde_json::to_string(&event)?);
        }
    }
    Ok(())
}

fn options(session: &Session) -> String {
    format!("model={} mode={} effort={}", session.model.as_str(), mode_name(session.mode), effort_name(&session.effort))
}

fn described(agents: &Agents, kind: AgentKind) -> anyhow::Result<&AgentDescription> {
    match agents.of(kind) {
        Some(agent) => Ok(agent),
        None => bail!("the hub doesn't describe {}, so it can't say what its modes are", kind.as_str()),
    }
}

/// A level from a newer hub has no name here.
pub(crate) fn effort_name(effort: &Effort) -> &str {
    if effort == &Effort::Unset { "unset" } else { effort.as_str().unwrap_or("unknown") }
}

pub(crate) fn find_session(client: &Connection, query: &str) -> anyhow::Result<Session> {
    if let Ok(session) = client.session_get(&query.into()) {
        return Ok(session);
    }
    let workspaces = client.workspace_list(true)?;
    let mut by_prefix = Vec::new();
    for workspace in &workspaces {
        let sessions = client.session_list(&workspace.id)?;
        if workspace.name == query {
            if let Some(newest) = sessions.iter().rfind(|s| s.is_open()) {
                return Ok(newest.clone());
            }
            bail!("workspace {query} has no open sessions. Start one with `roundhouse session new {query}`");
        }
        by_prefix.extend(sessions.into_iter().filter(|s| s.id.as_str().starts_with(query)));
    }
    match by_prefix.len() {
        0 => bail!("no session matches {query}"),
        1 => Ok(by_prefix.remove(0)),
        n => bail!("{query} matches {n} sessions. Use more of the ID"),
    }
}

pub(crate) fn follow(
    client: &Connection,
    session_id: &SessionId,
    from: Seq,
    until_idle: bool,
    json: bool,
) -> anyhow::Result<()> {
    let mut printer = printer(client, session_id, json)?;
    let mut following = Following::starting_at(from);
    // A status from a newer hub doesn't say it's done, so following goes on.
    let finished = |following: Following| -> anyhow::Result<bool> {
        let session = client.session_get(session_id)?;
        Ok(following.has_all(session.last_seq) && session.status.is_done())
    };
    loop {
        let subscription = client.follow_session(session_id, following.next())?;
        for item in &subscription.items {
            let check = match item {
                SubscriptionItem::Event(event) => {
                    following.saw(event.seq);
                    if let Some(printer) = &mut printer {
                        // The workspace and its first chat may both have been made since we attached.
                        if let EventBody::UserPrompt { from: PromptFrom::Follow { news, .. }, .. } = &event.body
                            && let Some(words) = client_core::follows::words(news)
                            && words.subject.is_live()
                            && words.subject.live_name(&printer.records).is_none()
                            && let Ok(records) = client.records()
                        {
                            printer.records = held(records);
                        }
                        printer.event(&event);
                    } else {
                        println!("{}", serde_json::to_string(&event)?);
                    }
                    matches!(
                        event.body,
                        EventBody::AgentState { .. } | EventBody::TurnEnded { .. } | EventBody::AgentExited { .. }
                    )
                }
                SubscriptionItem::Delta(delta) => {
                    if let Some(printer) = &mut printer {
                        printer.delta(&delta);
                    }
                    false
                }
                SubscriptionItem::Tail(tail) => {
                    if let Some(printer) = &mut printer {
                        printer.tail(&tail);
                    }
                    true
                }
                SubscriptionItem::Listed(_)
                | SubscriptionItem::Notice(_)
                | SubscriptionItem::Terminal(_)
                | SubscriptionItem::TerminalPicture(_) => false,
            };
            if until_idle && check && finished(following)? {
                return Ok(());
            }
        }
        // Printing fell behind the agent, so it carries on from the last event printed.
        if subscription.ended() != Some(Ended::FellBehind) {
            std::io::stdout().flush().ok();
            let next = following.next();
            bail!("lost the hub before event {next}. Resume with `attach --from {next}`");
        }
    }
}

#[derive(Clone, Copy)]
struct Following {
    next: Seq,
}

impl Following {
    /// Starts no earlier than the first seq, since from 0 no `last_seq` would be before `next`, so `--until-idle` on a
    /// chat with no events would wait for good.
    fn starting_at(from: Seq) -> Self {
        Self { next: from.max(Seq::FIRST) }
    }

    fn saw(&mut self, seq: Seq) {
        self.next = seq.next();
    }

    fn next(self) -> Seq {
        self.next
    }

    fn has_all(self, last_seq: Seq) -> bool {
        last_seq < self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_from_a_newer_hub_is_shown_as_unknown_rather_than_as_none() {
        let shown = [&Effort::Max, &Effort::Unknown].map(effort_name);

        assert_eq!(shown, ["max", "unknown"]);
    }

    #[test]
    fn following_from_0_has_every_event_of_a_chat_with_none() {
        let following = Following::starting_at(Seq::default());

        assert!(following.has_all(Seq::default()));
        assert_eq!(following.next(), Seq::FIRST, "and asks from the first");
    }

    #[test]
    fn following_has_every_event_once_it_has_printed_the_newest() {
        let mut following = Following::starting_at(Seq::FIRST);

        following.saw(Seq::new(7));

        assert!(following.has_all(Seq::new(7)));
        assert!(!following.has_all(Seq::new(8)), "not once another is recorded");
        assert_eq!(following.next(), Seq::new(8));
    }

    #[test]
    fn following_again_from_where_it_stopped_asks_for_that_event_first() {
        let following = Following::starting_at(Seq::new(8));

        assert_eq!(following.next(), Seq::new(8));
        assert!(following.has_all(Seq::new(7)), "having printed everything before it last time");
        assert!(!following.has_all(Seq::new(8)));
    }
}
