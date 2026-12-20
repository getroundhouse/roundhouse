use std::sync::LazyLock;

use gpui_kit::SharedString;
use gpui_kit::component::highlighter::{LanguageConfig, LanguageRegistry};

use super::grammars::GRAMMARS;

static LANGUAGES: LazyLock<&'static LanguageRegistry> = LazyLock::new(|| {
    let registry: &'static LanguageRegistry = LanguageRegistry::singleton();
    for grammar in GRAMMARS {
        registry.register(grammar.name, &grammar.config());
    }
    if let Some(mut diff) = registry.language("diff") {
        diff.highlights = include_str!("../../queries/diff.scm").into();
        registry.register("diff", &diff);
    }
    for (name, aliases) in ALIASES {
        if let Some(config) = registry.language(name) {
            for alias in *aliases {
                registry.register(alias, &config);
            }
        }
    }
    registry
});

/// In lower case, beyond the aliases the kit gives its languages.
const ALIASES: &[(&str, &[&str])] = &[
    ("bash", &["shell", "zsh", "fish", "console"]),
    ("csharp", &["c#"]),
    ("c", &["h"]),
    ("cpp", &["hpp", "hh", "hxx", "cc", "cxx", "metal", "cu", "cuh"]),
    ("javascript", &["mjs", "cjs", "jsx"]),
    ("typescript", &["mts", "cts"]),
    ("python", &["pyi"]),
    ("make", &["mk", "gnumakefile"]),
    ("html", &["htm"]),
    ("css", &["sass", "less"]),
    ("diff", &["patch"]),
    ("elixir", &["exs"]),
    ("erb", &["rhtml"]),
    ("graphql", &["gql", "graphqls"]),
    ("json", &["jsonl", "ndjson"]),
    ("hcl", &["tf", "tfvars", "terraform"]),
    ("dockerfile", &["containerfile", "docker"]),
    (
        "xml",
        &[
            "svg",
            "xsd",
            "xsl",
            "xslt",
            "plist",
            "entitlements",
            "csproj",
            "fsproj",
            "vbproj",
            "vcxproj",
            "props",
            "targets",
            "xaml",
            "storyboard",
            "xib",
            "resx",
            "nuspec",
            "rss",
            "atom",
        ],
    ),
    ("powershell", &["ps1", "psm1", "psd1", "pwsh"]),
    ("erlang", &["erl", "hrl"]),
    // systemd's units, and the ones Podman's Quadlet turns into units, are written as INI. Not `build`, since that's
    // also `meson.build`'s, nor `path` or `target`, which say too little to be sure of.
    (
        "ini",
        &[
            "cfg",
            "editorconfig",
            "gitconfig",
            "desktop",
            "properties",
            "service",
            "socket",
            "timer",
            "mount",
            "container",
            "pod",
            "kube",
            "volume",
            "network",
        ],
    ),
    ("starlark", &["bzl", "bazel", "star", "tiltfile"]),
    ("haskell", &["hs"]),
    ("jsonnet", &["libsonnet"]),
    ("bicep", &["bicepparam"]),
];

/// Its extension, or its whole name for one like `Makefile`.
pub fn language(path: &str) -> &str {
    let name = path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(_, extension)| extension)
}

/// `None` when no grammar is registered for it.
pub(super) fn resolve_language(language: &str) -> Option<SharedString> {
    let registry = *LANGUAGES;
    [language, language.to_ascii_lowercase().as_str()]
        .into_iter()
        .find_map(|token| registry.language(token))
        .filter(LanguageConfig::has_grammar)
        .map(|config| config.name)
}

/// Loads the languages now, so nothing waits on them later.
pub(super) fn register() {
    let _ = *LANGUAGES;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_highlighted_by_its_extension_or_its_name() {
        assert_eq!(language("/workspaces/aspen/src/signal.rs"), "rs");
        assert_eq!(language("crates/look/src/theme.json"), "json");
        assert_eq!(language("/workspaces/aspen/Makefile"), "Makefile");
        assert_eq!(language("/workspaces/aspen/.editorconfig"), "editorconfig");
    }

    #[test]
    fn a_language_is_found_by_what_a_code_fence_calls_it() {
        let found = |language| resolve_language(language).map(|name| name.to_string());

        assert_eq!(found("tsx"), Some("tsx".into()), "by its own extension, not as plain TypeScript");
        assert_eq!(found("Python"), Some("python".into()), "by its name, whatever its case");
        assert_eq!(found("Dockerfile"), Some("dockerfile".into()), "by a file's whole name");
        for language in ["csharp", "jsonc", "mdx", "ejs", "make", "Makefile", "md"] {
            assert!(found(language).is_some(), "{language}");
        }
    }

    #[test]
    fn every_other_name_finds_its_language_s_grammar() {
        for (name, aliases) in ALIASES {
            for alias in *aliases {
                assert_eq!(resolve_language(alias).as_deref(), Some(*name), "{alias}");
            }
        }
    }
}
