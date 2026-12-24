//! Plan, build and package a release on the builders. The workflow also builds this tool there, before any signing
//! key is available. Signing and publishing jobs run that same executable. Providers publish independently, as
//! `docs/decisions/providers-are-published-apart.md` says.
//!
//! A run's steps share a folder for each target, `WORK`, which holds `releases/`, where packaging put what it made.
//! Each step holds only the key it needs. The bucket holds a signed manifest for each app build,
//! a signed channel for each target and a separate list for each target with providers.
//!
//! See the publisher README for the commands and a local release with a throwaway signing key.
//!
//! `--store` takes `s3://BUCKET`, with `S3_ENDPOINT`, `S3_REGION`, `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`,
//! or a folder to try a run without a bucket. A run uploads the feed or list and its signature under `staging/`
//! first, and whichever of the two matches its signature and is newer is where the next run starts. The
//! key a signature is checked against is the app's, which is built in, as `crates/update-feed` says.
//!
//! Each step shares one S3 client across up to four files and reports each object's transfer time on stderr.
//! Large uploads send up to four 16 MiB parts at a time per file. Smaller files go in a single request.
//! The bucket copies installers and hub archives to their current download URLs before the channel advances.

mod build;
mod built;
mod checking;
mod cli;
mod package;
mod program;
mod provider_channels;
mod provider_inputs;
mod provider_plan;
mod provider_promotion;
mod providers;
mod qualify;
mod release;
mod report;
mod s3;
mod sign;
mod signed;
mod smoke;
mod store;
#[cfg(test)]
mod tests;
mod work;

fn main() -> anyhow::Result<()> {
    cli::run()
}
