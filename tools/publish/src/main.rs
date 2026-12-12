//! Publishes what a release's workflow built, from the job that holds its keys. The workflow builds it in a job
//! that holds none. For now it publishes only a platform's list of providers, as
//! `docs/decisions/providers-are-published-apart.md` says, and `tools/package/publish.py` publishes the rest.
//!
//! A run's steps share a folder for each channel, `WORK`, which holds `releases/`, where packaging put the archives.
//! Each step holds only the key it needs:
//!
//! ```text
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
//! STORE is `s3://BUCKET`, with `S3_ENDPOINT`, `S3_REGION` and the AWS CLI's usual credentials, or a folder, to try a
//! run without a bucket. The list and its signature are two uploads, so each run uploads the pair under `staging/`
//! first, and whichever of the two matches its signature and is newer is where the next run starts.

mod built;
mod checking;
mod cli;
mod providers;
mod store;
#[cfg(test)]
mod tests;
mod work;

fn main() -> anyhow::Result<()> {
    cli::run()
}
