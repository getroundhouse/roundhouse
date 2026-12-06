use std::path::{Path, PathBuf};

/// Which kind of provider a worker's instance is on, as the provider's adapter names itself, such as `microsandbox`, or
/// `local` for the hub's machine. It's the same on every hub, where the name a hub gives a provider is that hub's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderKind(String);

impl ProviderKind {
    /// Holds the kind for every process the worker starts, so a script can branch on it.
    pub const VARIABLE: &'static str = "ROUNDHOUSE_PROVIDER";

    pub fn new(kind: impl Into<String>) -> Self {
        Self(kind.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub setup: Option<String>,
    pub archive: Option<String>,
    /// Sets a machine up to be kept as the base image each new workspace starts as a copy of.
    pub base_image: Option<String>,
    pub file_include_globs: Option<String>,
}

impl Settings {
    /// What a file says for a workspace on `provider`: what its `[provider.<kind>]` section sets, and for the rest,
    /// what's at its top. Without a provider, or in one of Conductor's files, only what's at its top.
    fn parse(text: &str, provider: Option<&ProviderKind>) -> Result<Self, String> {
        let file: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let section = provider
            .and_then(|kind| file.get("provider")?.get(kind.as_str())?.as_table())
            .map_or_default(Self::in_table);
        Ok(section.or(Self::in_table(&file)))
    }

    fn in_table(table: &toml::Table) -> Self {
        let text = |value: Option<&toml::Value>| value.and_then(toml::Value::as_str).map(str::to_string);
        let script = |name: &str| text(table.get("scripts").and_then(|scripts| scripts.get(name)));
        Self {
            setup: script("setup"),
            archive: script("archive"),
            base_image: script("base_image"),
            file_include_globs: text(table.get("file_include_globs")),
        }
    }

    fn or(self, fallback: Self) -> Self {
        Self {
            setup: self.setup.or(fallback.setup),
            archive: self.archive.or(fallback.archive),
            base_image: self.base_image.or(fallback.base_image),
            file_include_globs: self.file_include_globs.or(fallback.file_include_globs),
        }
    }
}

/// The first file to set a value wins, most specific first: your own overrides, in the repository's checkout, then
/// what's committed on this branch, then your defaults. At each, Roundhouse's file, in `.roundhouse/`, comes before
/// Conductor's, in `.conductor/`, which is read so a repository set up for Conductor works here unchanged. Only
/// Roundhouse's files have sections for providers. A file that doesn't parse is skipped with a warning, because a typo
/// shouldn't stop a workspace.
pub fn load_settings(
    checkout: Option<&Path>,
    worktree: &Path,
    home: Option<&Path>,
    provider: Option<&ProviderKind>,
    warnings: &mut Vec<String>,
) -> Settings {
    let mut files: Vec<(PathBuf, Option<&ProviderKind>)> = Vec::new();
    if let Some(checkout) = checkout {
        files.push((checkout.join(".roundhouse/settings.local.toml"), provider));
        files.push((checkout.join(".conductor/settings.local.toml"), None));
    }
    files.push((worktree.join(".roundhouse/settings.toml"), provider));
    files.push((worktree.join(".conductor/settings.toml"), None));
    files.extend(home.map(|home| (home.join(".conductor/settings.toml"), None)));
    let mut settings = Settings::default();
    for (file, provider) in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        match Settings::parse(&text, provider) {
            Ok(layer) => settings = settings.or(layer),
            Err(e) => warnings.push(format!("ignoring {}: {e}", file.display())),
        }
    }
    settings
}
