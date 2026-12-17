use protocol::client::mcp_oauth::Settings;
use protocol::model::ToolScopes;

#[derive(Clone)]
pub struct Permissions {
    issuer: String,
    required: Vec<String>,
    pub all: Vec<String>,
    pub chosen: Vec<String>,
}

impl Permissions {
    pub fn of(settings: &Settings) -> Self {
        Self {
            issuer: settings.issuer.clone(),
            required: settings.required.clone(),
            all: settings.offered.clone(),
            chosen: settings.selected.clone(),
        }
    }

    pub fn required(&self, id: &str) -> bool {
        self.required.iter().any(|s| s == id)
    }

    pub fn matches(&self, query: &str) -> Vec<String> {
        let query = query.trim().to_lowercase();
        self.all
            .iter()
            .filter(|id| {
                id.to_lowercase().contains(&query) || description(&self.issuer, id).to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    pub fn set(&mut self, ids: &[String], checked: bool) {
        for id in ids {
            if checked && !self.chosen.contains(id) {
                self.chosen.push(id.clone());
            }
            if !checked && !self.required(id) {
                self.chosen.retain(|had| had != id);
            }
        }
    }

    pub fn add(&mut self, value: &str) -> Result<(), &'static str> {
        let ids = value.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let mut all = self.all.clone();
        for id in &ids {
            if !all.contains(id) {
                all.push(id.clone());
            }
        }
        if ids.is_empty() || ToolScopes::of(&all).iter().len() != all.len() {
            return Err("Check the scope names. You can add up to 128 scopes of 200 characters each.");
        }
        self.all = all;
        self.set(&ids, true);
        Ok(())
    }
}

/// A familiar identifier can mean something different at another issuer. Keep the exact scope visible.
pub fn description<'a>(issuer: &str, id: &'a str) -> &'a str {
    match issuer {
        "https://accounts.google.com" => google(id),
        "https://mcp.slack.com" => slack(id),
        _ => id,
    }
}

fn google(id: &str) -> &str {
    if id == "https://mail.google.com/" {
        return "Read, send and permanently delete all your email";
    }
    match id.strip_prefix("https://www.googleapis.com/auth/") {
        Some("drive.readonly") => "View and download all your files",
        Some("drive.file") => "Manage files you open or share with this app",
        Some("drive") => "View and manage all your files",
        Some("gmail.readonly") => "Read your email",
        Some("gmail.send") => "Send email",
        Some("gmail.send.self") => "Send email to yourself",
        Some("gmail.modify") => "Read, compose, send and modify email",
        Some("gmail.compose") => "Manage drafts and send email",
        Some("gmail.drafts") => "Manage drafts",
        Some("gmail.drafts.create") => "Create drafts",
        Some("gmail.drafts.readonly") => "Read drafts",
        Some("gmail.labels") => "Manage labels",
        Some("gmail.labels.create") => "Create labels",
        Some("gmail.labels.readonly") => "View labels",
        Some("gmail.messages") => "Manage messages",
        Some("gmail.messages.delete") => "Delete messages",
        Some("gmail.messages.modify") => "Modify messages",
        Some("gmail.messages.readonly") => "Read messages",
        Some("gmail.metadata") => "View message headers and labels",
        Some("gmail.settings.basic") => "Manage basic email settings",
        Some("gmail.settings.filters") => "Manage email filters",
        Some("gmail.settings.filters.readonly") => "View email filters",
        Some("calendar.events.readonly") => "View events on your calendars",
        Some("calendar.events.freebusy") => "See when you’re free or busy",
        Some("calendar.events") => "View and edit events",
        Some("calendar.readonly") => "View your calendars",
        Some("calendar") => "View, edit, share and delete calendars",
        Some("calendar.acls") => "Manage calendar sharing permissions",
        Some("calendar.calendarlist") => "Manage your calendar subscriptions",
        Some("calendar.calendarlist.readonly") => "View your calendar subscriptions",
        Some("calendar.calendars") => "Manage calendar properties",
        Some("calendar.calendars.readonly") => "View calendar properties",
        Some("calendar.freebusy") => "View availability on calendars",
        Some("calendar.settings.readonly") => "View calendar settings",
        _ => id,
    }
}

fn slack(id: &str) -> &str {
    match id {
        "users:read" => "View people in your workspace",
        "users:read.email" => "View email addresses",
        "canvases:read" => "View canvases",
        "canvases:write" => "Manage canvases",
        "channels:read" => "View public channels",
        "channels:history" => "Read messages in public channels",
        "channels:write" => "Manage public channels",
        "chat:write" => "Send messages",
        "emoji:read" => "View custom emoji",
        "files:read" => "View files",
        "files:write" => "Upload, edit and delete files",
        "groups:history" => "Read messages in private channels",
        "groups:read" => "View private channels",
        "groups:write" => "Manage private channels",
        "im:history" => "Read direct messages",
        "im:read" => "View direct message conversations",
        "im:write" => "Start direct message conversations",
        "lists:read" => "View lists",
        "lists:write" => "Manage lists",
        "mpim:history" => "Read group direct messages",
        "mpim:read" => "View group conversations",
        "mpim:write" => "Start group conversations",
        "pins:read" => "View pinned items",
        "pins:write" => "Pin and unpin items",
        "reactions:read" => "View reactions",
        "reactions:write" => "Add and remove reactions",
        "search:read.files" => "Search files",
        "search:read.im" => "Search direct messages",
        "search:read.mpim" => "Search group direct messages",
        "search:read.private" => "Search private channels",
        "search:read.public" => "Search public channels",
        "search:read.users" => "Search for people",
        "todos:read" => "View to-do items",
        "todos:write" => "Manage to-do items",
        _ => id,
    }
}
