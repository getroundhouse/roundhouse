use protocol::link::Link;
use protocol::model::{ProjectId, Seq, SessionId, WorkspaceId};
use protocol::worker::reads::{
    DiffPosition, FilePosition, ListWorkspaces, ListedChats, ListedStatus, MOST_TURNS, ReadPrompts, ReadTranscript,
    ReadWorkspaceDiff, SearchTranscript, TranscriptWindow,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub(super) struct Input<'a>(Option<&'a Map<String, Value>>);

pub(super) enum Transcript {
    Events { messages: bool },
    Prompts(ReadPrompts),
    Conversation(ReadTranscript),
}

pub(super) fn invalid(field: &str) -> Value {
    let message = match field {
        "query" => "Give the text to find.",
        "since" | "until" => "Give a date and time with a time zone, such as 2026-01-01T00:00:00Z.",
        "turns" => "Give a whole number from 1 to 20.",
        "view" => "Choose prompts, conversation, expanded, diagnostics or timeline.",
        "before" => "Use the before value from the previous page.",
        "after" => "Use the after value from the previous page with the same filters.",
        "status" => "Give a list of workspace statuses.",
        "chats" => "Choose open or all.",
        "paths" => "Give a list of nonempty paths.",
        "project" => "Give a project link from list_projects.",
        "workspace" => "Give a workspace link.",
        _ => "Use the type in the tool's input schema.",
    };
    json!({"code":"invalid_input","field":field,"message":message})
}

impl<'a> Input<'a> {
    pub(super) fn read(params: &'a Map<String, Value>, schema: &Value) -> Result<Self, Value> {
        let args = match params.get("arguments") {
            None => None,
            Some(Value::Object(map)) => Some(map),
            Some(_) => return Err(invalid("arguments")),
        };
        if let Some(map) = args {
            for (field, value) in map {
                if schema["properties"].get(field).is_none() {
                    let message =
                        if field == "turns" { "Use get_transcript to read turns." } else { "Remove this input." };
                    return Err(json!({"code":"unexpected_input","field":field,"message":message}));
                }
                if value.is_null() {
                    return Err(invalid(field));
                }
            }
        }
        Ok(Self(args))
    }

    pub(super) fn field<T: Deserialize<'a>>(&self, name: &str) -> Result<Option<T>, Value> {
        self.0.and_then(|args| args.get(name)).map(|v| T::deserialize(v).map_err(|_| invalid(name))).transpose()
    }

    fn link(&self, field: &str) -> Result<Option<Link>, Value> {
        self.field::<&str>(field)?
            .map(|s| {
                s.parse().map_err(|_| {
                    json!({"code":"invalid_link","field":field,
            "message":"Give a Roundhouse link starting with roundhouse://."})
                })
            })
            .transpose()
    }

    pub(super) fn only(&self, allowed: &[&str]) -> Result<(), Value> {
        if let Some(field) = self.0.and_then(|args| args.keys().find(|key| !allowed.contains(&key.as_str()))) {
            let message = "Omit this input for this view or continuation.";
            return Err(json!({"code":"invalid_input","field":field,"message":message}));
        }
        Ok(())
    }

    pub(super) fn chat(&self, caller: &SessionId) -> Result<SessionId, Value> {
        Ok(self.chat_link()?.unwrap_or_else(|| caller.clone()))
    }

    pub(super) fn chat_link(&self) -> Result<Option<SessionId>, Value> {
        match self.link("chat")? {
            Some(Link::Session(id)) => Ok(Some(id)),
            None => Ok(None),
            Some(link) => Err(wrong("chat", &link, "chat")),
        }
    }

    pub(super) fn project_link(&self, field: &str) -> Result<Option<ProjectId>, Value> {
        match self.link(field)? {
            Some(Link::Project(id)) => Ok(Some(id)),
            None => Ok(None),
            Some(link) => Err(wrong(field, &link, "project")),
        }
    }

    pub(super) fn workspace_link(&self, field: &str) -> Result<Option<WorkspaceId>, Value> {
        match self.link(field)? {
            Some(Link::Workspace(id)) => Ok(Some(id)),
            Some(link) => Err(wrong(field, &link, "workspace")),
            None => Ok(None),
        }
    }

    pub(super) fn workspace(&self, caller: &WorkspaceId) -> Result<WorkspaceId, Value> {
        Ok(self.workspace_link("workspace")?.unwrap_or_else(|| caller.clone()))
    }

    pub(super) fn list(&self, project_id: Option<ProjectId>) -> Result<ListWorkspaces, Value> {
        let status = self.field::<Vec<ListedStatus>>("status")?.unwrap_or_default();
        if status.contains(&ListedStatus::Unknown) {
            return Err(invalid("status"));
        }
        let chats = match self.field::<&str>("chats")? {
            None | Some("open") => ListedChats::Open,
            Some("all") => ListedChats::All,
            Some(_) => return Err(invalid("chats")),
        };
        Ok(ListWorkspaces {
            project_id,
            status,
            started_by_me: self.field("started_by_me")?.unwrap_or_default(),
            archived: self.field("archived")?.unwrap_or_default(),
            chats,
            before: self.workspace_link("before")?,
        })
    }

    pub(super) fn transcript(&self, caller: &SessionId) -> Result<Transcript, Value> {
        let view = self.field::<&str>("view")?;
        if let Some(name @ ("diagnostics" | "timeline")) = view {
            return Ok(Transcript::Events { messages: name == "timeline" });
        }
        self.only(&["chat", "turns", "before", "view"])?;
        let turns = self.field::<u32>("turns")?.unwrap_or(1);
        let before = self.field::<Seq>("before")?;
        if !(1..=MOST_TURNS).contains(&turns) {
            return Err(invalid("turns"));
        }
        if before.is_some_and(|n| n.get() == 0 || n.get() > i64::MAX.cast_unsigned()) {
            return Err(invalid("before"));
        }
        let window = TranscriptWindow { chat: self.chat(caller)?, turns, before };
        match view {
            Some("prompts") => Ok(Transcript::Prompts(ReadPrompts(window))),
            None | Some("conversation") => Ok(Transcript::Conversation(ReadTranscript { window, passages: false })),
            Some("expanded") => Ok(Transcript::Conversation(ReadTranscript { window, passages: true })),
            Some(_) => Err(invalid("view")),
        }
    }

    pub(super) fn search(&self, project_id: Option<ProjectId>) -> Result<SearchTranscript, Value> {
        let date = |field| {
            self.field::<&str>(field)?.map(|t| super::search::millis(t).ok_or_else(|| invalid(field))).transpose()
        };
        let before = self
            .field::<super::search::Cursor>("before")?
            .map(|p| p.position().ok_or_else(|| invalid("before")))
            .transpose()?;
        let search = SearchTranscript {
            project_id,
            query: self.field("query")?.ok_or_else(|| invalid("query"))?,
            workspace: self.workspace_link("workspace")?,
            chat: self.chat_link()?,
            kind: self.field("kind")?,
            from: self.field("from")?,
            since_ms: date("since")?,
            until_ms: date("until")?,
            before,
        };
        search.needle().map_err(|error| super::search::invalid(&search, &error))?;
        Ok(search)
    }

    pub(super) fn diff(&self) -> Result<ReadWorkspaceDiff, Value> {
        let workspace = self.workspace_link("workspace")?.ok_or_else(|| invalid("workspace"))?;
        let paths = self.field::<Vec<String>>("paths")?.unwrap_or_default();
        if paths.iter().any(String::is_empty) {
            return Err(invalid("paths"));
        }
        let after = self.field::<After>("after")?.map(DiffPosition::from);
        let read = ReadWorkspaceDiff { workspace, paths, after };
        read.valid_position().then_some(read).ok_or_else(|| invalid("after"))
    }
}

fn wrong(field: &str, link: &Link, expected: &str) -> Value {
    json!({"code":"wrong_link_kind","field":field,"message":format!("This is a {} link. Give a {expected} link.",link.kind())})
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum After {
    Listed {
        base_commit: String,
        path: String,
        untracked: bool,
        #[serde(default = "first")]
        occurrence: usize,
    },
    Selected {
        base_commit: String,
        paths_read: usize,
    },
}

fn first() -> usize {
    1
}

impl From<After> for DiffPosition {
    fn from(value: After) -> Self {
        match value {
            After::Listed { base_commit, path, untracked, occurrence } => {
                Self { base_commit: base_commit.into(), position: FilePosition::Listed { path, untracked, occurrence } }
            }
            After::Selected { base_commit, paths_read } => {
                Self { base_commit: base_commit.into(), position: FilePosition::Selected { paths_read } }
            }
        }
    }
}
