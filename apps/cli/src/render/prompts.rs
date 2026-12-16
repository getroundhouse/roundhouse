use client_core::follows::Subject;
use client_core::records::Snapshot;
use protocol::attachment::Attachment;
use protocol::model::{Seq, SessionId};
use protocol::prompt::PromptFrom;

use super::Printer;

impl Printer {
    pub(super) fn prompt(&mut self, seq: Seq, from: &PromptFrom, text: &str, attachments: &[Attachment]) {
        self.line(seq, &prompted(&self.records, from, text, attachments));
    }
}

pub(super) fn prompted(records: &Snapshot, from: &PromptFrom, text: &str, attachments: &[Attachment]) -> String {
    let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
    let carried = if names.is_empty() { String::new() } else { format!(" [attached: {}]", names.join(", ")) };
    let chat = |id: &SessionId| format!("chat {}", Subject::Chat(id.clone()).with_link(records));
    let response = |by: Option<&SessionId>| match by {
        Some(id) => format!("hub, with a response from {}", chat(id)),
        None => "hub, with your response".to_string(),
    };
    let who = match from {
        PromptFrom::Person => "you".to_string(),
        PromptFrom::ProposalResponse { by, .. } => response(by.as_ref()),
        PromptFrom::QuestionReply { reply, .. } => response(reply.by.as_ref()),
        // In the app's words, which name what happened, rather than in what the hub told the agent.
        PromptFrom::Follow { news, .. } if let Some(words) = client_core::follows::words(news) => {
            return format!("hub: {}{carried}", words.with_link(records));
        }
        PromptFrom::Session { session } => chat(session),
        PromptFrom::Follow { .. } | PromptFrom::Unknown => "hub".to_string(),
    };
    format!("{who}: {text}{carried}")
}
