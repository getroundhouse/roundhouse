/// Whether agents may use the apps of the machines their workspaces run on, off on every hub until a person turns it
/// on, since those apps can be the person's.
pub(super) const COMPUTER_ON: &str = r"
    ALTER TABLE hub_settings ADD COLUMN computer_on INTEGER NOT NULL DEFAULT 0;
";
