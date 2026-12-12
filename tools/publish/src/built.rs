//! What a build says of its providers, which `tools/build.sh --providers` writes beside them from what
//! each provider's `describe` prints.

use std::fs;
use std::path::Path;

use anyhow::Context as _;
use serde::Deserialize;

use crate::work::names_a_file;

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Built {
    pub(crate) name: String,
    /// The one version of the provider protocol it speaks.
    #[serde(rename = "providerVersion")]
    pub(crate) provider_version: u32,
}

pub(crate) fn read(path: &Path) -> anyhow::Result<Vec<Built>> {
    let said =
        fs::read(path).with_context(|| format!("reading which providers the build has from {}", path.display()))?;
    parse(&said).with_context(|| {
        format!("{} doesn't say each of the build's providers once, as its name and providerVersion", path.display())
    })
}

fn parse(said: &[u8]) -> anyhow::Result<Vec<Built>> {
    let built: Vec<Built> = serde_json::from_slice(said)?;
    for (at, provider) in built.iter().enumerate() {
        anyhow::ensure!(names_a_file(&provider.name), "{:?} isn't a provider's name", provider.name);
        anyhow::ensure!(provider.provider_version >= 1, "{} speaks no version of the provider protocol", provider.name);
        anyhow::ensure!(
            built[..at].iter().all(|other| other.name != provider.name),
            "{} is there twice",
            provider.name
        );
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(name: &str, provider_version: u32) -> Built {
        Built { name: name.into(), provider_version }
    }

    #[test]
    fn a_build_says_each_provider_s_name_and_the_provider_version_it_speaks() {
        let said = br#"[{"name":"microsandbox","providerVersion":1},{"name":"cloud-sandbox","providerVersion":2}]"#;

        assert_eq!(parse(said).unwrap(), [built("microsandbox", 1), built("cloud-sandbox", 2)]);
        assert!(parse(b"[]").unwrap().is_empty());
    }

    #[test]
    fn what_a_build_says_is_refused_unless_it_s_each_provider_once_by_a_name_a_file_can_have() {
        for wrong in [
            r#"{"microsandbox":1}"#,
            r#"[{"name":"microsandbox"}]"#,
            r#"[{"name":"microsandbox","providerVersion":1,"path":"/tmp/provider"}]"#,
            r#"[{"name":"microsandbox","providerVersion":"1"}]"#,
            r#"[{"name":"microsandbox","providerVersion":0}]"#,
            r#"[{"name":"../microsandbox","providerVersion":1}]"#,
            r#"[{"name":"Microsandbox","providerVersion":1}]"#,
            r#"[{"name":"micro--sandbox","providerVersion":1}]"#,
            r#"[{"name":"","providerVersion":1}]"#,
            r#"[{"name":"microsandbox","providerVersion":1},{"name":"microsandbox","providerVersion":2}]"#,
        ] {
            assert!(parse(wrong.as_bytes()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_file_that_isn_t_there_is_an_error_that_names_it() {
        let failed = read(Path::new("/nowhere/providers.json")).unwrap_err();

        assert!(failed.to_string().contains("/nowhere/providers.json"), "{failed}");
    }
}
