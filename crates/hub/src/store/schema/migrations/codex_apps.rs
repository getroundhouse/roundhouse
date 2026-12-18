/// Whether Codex chats using the machine's login may use Codex's hosted apps, off on every hub until a person turns it
/// on.
pub(super) const CODEX_APPS_ON: &str = r"
    ALTER TABLE hub_settings ADD COLUMN codex_apps_on INTEGER NOT NULL DEFAULT 0;
";
