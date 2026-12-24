//! Only main pushes for the exact release count. Provider jobs and the advisory
//! Windows suite run independently of the app.

use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use distributions::Target;
use serde_json::Value;

use crate::program;

pub(crate) fn run(version: &str) -> anyhow::Result<()> {
    let commit = distributions::release_commit(Path::new("."), version)?;
    println!("## Qualification for {version} at `{commit}`\n");
    if let Err(error) = qualify(&commit, None, api) {
        println!("Qualification stopped. See the job log for the missing or failed check.");
        return Err(error);
    }
    println!("All required checks passed for {version}.");
    Ok(())
}

pub(crate) fn provider(version: &str, target: Target) -> anyhow::Result<()> {
    let commit = distributions::release_commit(Path::new("."), version)?;
    println!("## Provider qualification for {version} on {} at `{commit}`\n", target.name());
    qualify(&commit, Some(target), api)
}

fn qualify(commit: &str, provider: Option<Target>, api: impl Fn(&str) -> anyhow::Result<Value>) -> anyhow::Result<()> {
    let mut passed = true;
    for workflow in ["ci", "release"] {
        let response =
            api(&format!("workflows/{workflow}.yml/runs?branch=main&event=push&head_sha={commit}&per_page=1"))?;
        let run = &response["workflow_runs"][0];
        let id = run["id"].as_u64().with_context(|| format!("missing {workflow} push for {commit}"))?;
        let url = run["html_url"].as_str().context("missing workflow URL")?;
        println!("### [{workflow} run {id}]({url})\n");
        ensure!(
            run["event"] == "push"
                && run["head_branch"] == "main"
                && run["head_sha"] == commit
                && run["path"] == format!(".github/workflows/{workflow}.yml"),
            "unexpected {workflow} run for {commit}"
        );
        let jobs = api(&format!("runs/{id}/jobs?filter=latest&per_page=100"))?;
        let jobs = jobs["jobs"].as_array().context("missing workflow jobs")?;
        if workflow == "ci" {
            passed &= result("Main CI", run["conclusion"] == "success" && success(jobs, "checks", commit, None));
        } else if let Some(target) = provider {
            passed &= provider_passed(jobs, target, commit);
        } else {
            for target in Target::ALL {
                let name = target.name();
                let job = if target == Target::MacosArm64 { "release-macos" } else { "package" };
                passed &= result(name, success(jobs, &format!("{name} / {job}"), commit, Some("Check what apps read")));
            }
        }
        println!();
    }
    ensure!(passed, "{commit} did not pass all required checks");
    Ok(())
}

fn provider_passed(jobs: &[Value], target: Target, commit: &str) -> bool {
    let build = match target {
        Target::MacosArm64 => "build-providers / build-providers-macos",
        Target::LinuxAmd64 => "build-providers / build-providers-linux (amd64) / build",
        Target::LinuxArm64 => "build-providers / build-providers-linux (arm64) / build",
        Target::WinArm64 | Target::WinAmd64 => return false,
    };
    let mut passed = result(build, success(jobs, build, commit, Some("Check the packaged providers")));
    if target == Target::MacosArm64 {
        let job = "build-providers / sign-providers-macos";
        passed &= result(job, success(jobs, job, commit, Some("Package, sign and notarize")));
    }
    passed &= result("Provider publication", success(jobs, "publish-providers", commit, Some("Check what hubs read")));
    passed
}

fn api(path: &str) -> anyhow::Result<Value> {
    let path = format!("repos/{{owner}}/{{repo}}/actions/{path}");
    Ok(serde_json::from_slice(&program::output(Command::new("gh").args(["api", &path]))?)?)
}

fn result(label: &str, passed: bool) -> bool {
    let outcome = if passed { "passed" } else { "failed or missing" };
    println!("- {label} {outcome}");
    passed
}

fn success(jobs: &[Value], name: &str, commit: &str, step: Option<&str>) -> bool {
    let mut matching = jobs.iter().filter(|job| job["name"] == name);
    let Some(job) = matching.next() else { return false };
    matching.next().is_none()
        && job["head_sha"] == commit
        && job["conclusion"] == "success"
        && step.is_none_or(|required| {
            job["steps"].as_array().is_some_and(|steps| {
                steps.iter().any(|step| step["name"] == required && step["conclusion"] == "success")
            })
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{qualify, success};

    #[test]
    fn qualification_finds_the_selected_commit_after_main_advances() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            crate::program::text(
                std::process::Command::new("git")
                    .current_dir(repo.path())
                    .args([
                        "-c",
                        "user.name=Tester",
                        "-c",
                        "user.email=test@example.test",
                        "-c",
                        "commit.gpgSign=false",
                    ])
                    .args(args),
            )
            .unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["commit", "--allow-empty", "-m", "candidate"]);
        let sha = git(&["rev-parse", "HEAD"]);
        let version = distributions::version(repo.path()).unwrap();
        git(&["commit", "--allow-empty", "-m", "later"]);
        assert_eq!(distributions::release_commit(repo.path(), &version).unwrap(), sha);
        assert!(distributions::release_commit(repo.path(), "0.1.3").is_err());
    }

    #[test]
    fn the_app_needs_main_ci_and_every_target_even_when_providers_fail() {
        let checks = json!([{"name": "checks", "head_sha": "candidate", "conclusion": "success"}]);
        let mut jobs = vec![json!({"name":"publish-providers", "conclusion":"failure"})];
        for name in [
            "macos-arm64 / release-macos",
            "linux-amd64 / package",
            "linux-arm64 / package",
            "win-amd64 / package",
            "win-arm64 / package",
        ] {
            jobs.push(json!({"name": name, "head_sha": "candidate", "conclusion": "success",
                "steps": [{"name": "Check what apps read", "conclusion": "success"}]}));
        }
        let passes = |ci: &str, checks: &serde_json::Value, jobs: &[_]| {
            qualify("candidate", None, |path| {
                let run = |workflow: &str, id: u64, conclusion: &str| {
                    json!({"workflow_runs": [{
                        "path":format!(".github/workflows/{workflow}.yml"),"id":id,"event":"push","head_branch":"main",
                        "head_sha":"candidate","html_url":"https://example.test/run","conclusion":conclusion
                    }]})
                };
                Ok(match path {
                    "workflows/ci.yml/runs?branch=main&event=push&head_sha=candidate&per_page=1" => run("ci", 1, ci),
                    "workflows/release.yml/runs?branch=main&event=push&head_sha=candidate&per_page=1" => {
                        run("release", 2, "failure")
                    }
                    "runs/1/jobs?filter=latest&per_page=100" => json!({"jobs":checks}),
                    "runs/2/jobs?filter=latest&per_page=100" => json!({"jobs":jobs}),
                    _ => panic!("unexpected request {path}"),
                })
            })
            .is_ok()
        };
        assert!(passes("success", &checks, &jobs));
        assert!(!passes("failure", &checks, &jobs));
        assert!(!passes("success", &json!([]), &jobs));
        let mut failed = checks.clone();
        failed[0]["conclusion"] = "failure".into();
        assert!(!passes("success", &failed, &jobs));
        for index in 1..jobs.len() {
            let mut missing = jobs.clone();
            missing.remove(index);
            assert!(!passes("success", &checks, &missing));
        }
    }

    #[test]
    fn providers_need_their_native_smoke_and_publication_but_no_app_jobs() {
        use distributions::Target::{LinuxAmd64, LinuxArm64, MacosArm64};

        let job = |name: &str, step: &str| {
            json!({
                "name": name, "head_sha": "candidate", "conclusion": "success",
                "steps": [{"name": step, "conclusion": "success"}],
            })
        };
        let mut jobs = vec![
            job("publish-providers", "Check what hubs read"),
            job("build-providers / build-providers-linux (amd64) / build", "Check the packaged providers"),
            job("build-providers / build-providers-macos", "Check the packaged providers"),
        ];
        let passed = |jobs: &[_], target| super::provider_passed(jobs, target, "candidate");
        assert!(passed(&jobs, LinuxAmd64));
        assert!(!passed(&jobs, LinuxArm64));
        assert!(!passed(&jobs, MacosArm64));
        jobs.push(job("build-providers / sign-providers-macos", "Package, sign and notarize"));
        assert!(passed(&jobs, MacosArm64));
        assert!(!passed(&jobs[1..], MacosArm64));
        jobs[1]["steps"][0]["conclusion"] = "skipped".into();
        assert!(!passed(&jobs, LinuxAmd64));
        assert!(passed(&jobs, MacosArm64));
    }

    #[test]
    fn a_successful_job_on_another_commit_or_with_a_skipped_public_check_cannot_qualify() {
        let mut job = json!({"name": "package", "head_sha": "candidate", "conclusion": "success",
            "steps": [{"name": "verify", "conclusion": "success"}]});
        let passes = |jobs: &[_]| success(jobs, "package", "candidate", Some("verify"));
        assert!(passes(std::slice::from_ref(&job)));
        assert!(!passes(&[]));
        assert!(!passes(&[job.clone(), job.clone()]));
        for (field, value) in [("head_sha", "newer"), ("name", "provider"), ("conclusion", "failure")] {
            let mut different = job.clone();
            different[field] = value.into();
            assert!(!passes(&[different]));
        }
        job["steps"][0]["conclusion"] = "skipped".into();
        assert!(!passes(&[job]));
    }
}
