//! Publishes what a release's workflow built, from the job that holds its keys. The workflow builds it in a job
//! that holds none. It publishes a release as an update, and a platform's list of providers, as
//! `docs/decisions/providers-are-published-apart.md` says.
//!
//! A run's steps share a folder for each channel, `WORK`, which holds `releases/`, where packaging put what it made.
//! Each step holds only the key it needs. CHANNEL is the platform: `macos-arm64`, `win-amd64` for Windows on amd64,
//! `win-arm64`, `linux-amd64` for Linux on amd64, or `linux-arm64`. A platform has its own feed,
//! `releases.<channel>.json`, and its own list, and all are in the one bucket.
//!
//! ```text
//! roundhouse-publish release prepare --channel CHANNEL --store STORE --version VERSION --work WORK
//!     Reads the published feed and checks its signature. If it lists VERSION, a run already published it: this makes
//!     sure apps get that feed, and prints `published`. Otherwise it refuses a VERSION that isn't newer than every
//!     published release, which no app would take. It puts the feed in WORK/base, and in WORK/releases with its
//!     newest full package, checked against it, for vpk to make a delta from, and prints `new`. On a channel that
//!     took over from an older one and has published nothing, the feed in WORK/base is the older channel's, so the
//!     releases it keeps carry over, and WORK/releases is left empty, since no app could use a delta from a package
//!     of the older channel.
//! roundhouse-publish release merge --channel CHANNEL --version VERSION --keep COUNT --worker-versions FILE --work WORK
//!     Writes the feed to sign and prints its path: the feed in WORK/base and the packages vpk made for VERSION in
//!     WORK/releases, checked against their files, with VERSION's full package saying its two floors, from FILE,
//!     which `tools/build.sh --package` wrote beside the binaries: which versions of the worker protocol its hub
//!     speaks, and the oldest release it updates from, if it says one. On a channel that publishes the hub as a
//!     separate archive, it also says which archive that is. It refuses a release that would leave an app on the
//!     newest published one no release to step to. It leaves out releases older than the newest COUNT, but for the
//!     newest of each floor, as its full package, since that's the release an app steps to while it can't take a
//!     newer one.
//! roundhouse-publish release bridge --channel CHANNEL --version VERSION --work WORK
//!     For a channel that took over from an older one, writes the older channel's feed to sign, listing only the
//!     full package of VERSION the feed in WORK/feed has and the full packages that feed keeps for apps to step to,
//!     and prints its path. Prints nothing for any other channel.
//! roundhouse-publish release record --channel CHANNEL --version VERSION --work WORK
//!     For a channel that publishes the hub as an archive, writes the record of VERSION's archive to sign, from the
//!     feed in WORK/feed, and prints its path. Prints nothing for any other channel.
//! roundhouse-publish release upload --channel CHANNEL --store STORE --version VERSION --work WORK
//!     Uploads the new packages, the hub's archive with its signed record, and what people download, then the signed
//!     feed, reads the feed back, then the older channel's feed, if `bridge` wrote one, and then deletes the packages
//!     that left the feed. A hub's archive and its record stay.
//! roundhouse-publish release check --channel CHANNEL --url URL --version VERSION --work WORK
//!     Checks that URL, where apps read the feed, serves the one in WORK/feed, VERSION's full package and hub
//!     archive, the record of that archive, if this run published one, and the older channel's feed, if this run
//!     published one, with each full package and hub archive it lists. A host with a cache can take a while to, so
//!     it tries for a minute.
//!
//! roundhouse-publish providers read --channel CHANNEL --store STORE --work WORK
//!     Keeps the published list in WORK/providers-base, once its signature matches, so the workflow never signs a
//!     list it only read from the bucket.
//! roundhouse-publish providers list --channel CHANNEL --version VERSION --built FILE --work WORK
//!     Writes the list to sign, and prints its path: the published one, with each provider FILE names as VERSION's,
//!     from its archive in WORK/releases, in place of the one listed that speaks the same version of the provider
//!     protocol. FILE is what `tools/build.sh --providers` wrote. Prints nothing for a build with no providers, and
//!     for one that a release as new was listed before.
//! roundhouse-publish providers upload --channel CHANNEL --store STORE --version VERSION --work WORK
//!     Uploads VERSION's providers and then the signed list, reads the list back, and deletes the providers that left
//!     it.
//! roundhouse-publish providers check --channel CHANNEL --url URL --version VERSION --work WORK
//!     Checks that URL, where hubs read the list, serves the one this run signed, and VERSION's providers.
//! ```
//!
//! STORE is `s3://BUCKET`, with `S3_ENDPOINT`, `S3_REGION`, `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`,
//! or a folder to try a run without a bucket. A run uploads the feed or list and its signature under `staging/`
//! first, and whichever of the two matches its signature and is newer is where the next run starts. The
//! key a signature is checked against is the app's, which is built in, as `crates/update-feed` says.
//!
//! Each step shares one S3 client across up to four files and reports each object's transfer time on stderr.
//! Large uploads send up to four 16 MiB parts at a time per file. Smaller files go in a single request.
//! A release uploads the hub archive once. The bucket copies it to the name people download. Both names must be in
//! place before the signed feed goes to staging, since a later run can recover from that feed.

mod built;
mod channel;
mod checking;
mod cli;
mod providers;
mod release;
mod s3;
mod signed;
mod store;
#[cfg(test)]
mod tests;
mod work;

fn main() -> anyhow::Result<()> {
    cli::run()
}
