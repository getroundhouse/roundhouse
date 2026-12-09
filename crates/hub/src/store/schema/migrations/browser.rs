/// Whether agents can use the hub's browser, off on every hub until a person turns it on, since it reaches whatever
/// the hub's machine does.
pub(super) const BROWSER_ON: &str = r"
    ALTER TABLE hub_settings ADD COLUMN browser_on INTEGER NOT NULL DEFAULT 0;
";
