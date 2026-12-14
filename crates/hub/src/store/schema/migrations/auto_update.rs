/// Whether a hub installed as a service updates itself once no client of it is in use, on for every hub, new or
/// updated, until someone turns it off.
pub(super) const AUTO_UPDATE: &str = r"
    ALTER TABLE hub_settings ADD COLUMN auto_update INTEGER NOT NULL DEFAULT 1;
";
