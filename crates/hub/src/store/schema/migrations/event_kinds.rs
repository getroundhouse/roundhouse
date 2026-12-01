/// So a read of one kind takes only those events, already in order. Without `seq`, SQLite took the order from the
/// primary key instead, and read every event of the session to find the few it wanted.
pub(super) const IN_ORDER: &str = r"
    DROP INDEX events_by_kind;
    CREATE INDEX events_by_kind ON events (session_id, kind, seq);
";
