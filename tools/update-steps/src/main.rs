//! Fails a change that would leave an app with no release to step to, as "A break in the worker protocol" in
//! `docs/standards/merging.md` says. It reads each feed where apps do, since a merge isn't always published.

mod platforms;

fn main() -> anyhow::Result<()> {
    platforms::leave_a_step(update_feed::FLOORS)
}
