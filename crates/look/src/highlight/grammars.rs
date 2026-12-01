//! The grammars `look` adds to the kit's, for languages it has none for.
//!
//! Each comes from a crate on crates.io, with the highlight query the crate ships, which the kit reads as Tree-sitter's
//! own highlighter does, giving a node the first pattern that captures it. For a crate that ships none, the query is a
//! copy of another project's, in this crate's `queries/`, which says where it came from and what was changed for the
//! kit to read it as its authors meant, since editors such as Neovim give a node the last pattern instead.
//!
//! A grammar's tables go into every app that shows code, the phone's too, from tens of kilobytes to megabytes each, so
//! a language is added for how often people have it, weighed against what it adds.

use gpui_kit::component::highlighter::LanguageConfig;
use tree_sitter_language::LanguageFn;

/// A language's grammar, and the query that colours what it parses.
pub(super) struct Grammar {
    /// The name the language is registered by, which `ALIASES` in `languages` adds its other names to.
    pub(super) name: &'static str,
    language: LanguageFn,
    highlights: &'static str,
}

impl Grammar {
    pub(super) fn config(&self) -> LanguageConfig {
        LanguageConfig::new(self.name, self.language.into(), Vec::new(), self.highlights, "", "")
    }
}

pub(super) const GRAMMARS: &[Grammar] = &[
    Grammar { name: "bicep", language: tree_sitter_bicep::LANGUAGE, highlights: tree_sitter_bicep::HIGHLIGHTS_QUERY },
    Grammar { name: "dart", language: tree_sitter_dart::LANGUAGE, highlights: tree_sitter_dart::HIGHLIGHTS_QUERY },
    Grammar {
        name: "dockerfile",
        language: tree_sitter_containerfile::LANGUAGE,
        highlights: tree_sitter_containerfile::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "elm", language: tree_sitter_elm::LANGUAGE, highlights: tree_sitter_elm::HIGHLIGHTS_QUERY },
    Grammar {
        name: "erlang",
        language: tree_sitter_erlang::LANGUAGE,
        highlights: tree_sitter_erlang::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "gleam", language: tree_sitter_gleam::LANGUAGE, highlights: tree_sitter_gleam::HIGHLIGHT_QUERY },
    Grammar {
        name: "graphql",
        language: tree_sitter_graphql::LANGUAGE,
        highlights: include_str!("../../queries/graphql.scm"),
    },
    Grammar {
        name: "haskell",
        language: tree_sitter_haskell::LANGUAGE,
        highlights: tree_sitter_haskell::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "hcl", language: tree_sitter_hcl::LANGUAGE, highlights: include_str!("../../queries/hcl.scm") },
    Grammar { name: "ini", language: tree_sitter_ini::LANGUAGE, highlights: tree_sitter_ini::HIGHLIGHTS_QUERY },
    Grammar {
        name: "jsonnet",
        language: tree_sitter_jsonnet::LANGUAGE,
        highlights: tree_sitter_jsonnet::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "nix", language: tree_sitter_nix::LANGUAGE, highlights: tree_sitter_nix::HIGHLIGHTS_QUERY },
    Grammar {
        name: "powershell",
        language: tree_sitter_powershell::LANGUAGE,
        highlights: tree_sitter_powershell::HIGHLIGHTS_QUERY,
    },
    Grammar {
        name: "prisma",
        language: tree_sitter_prisma::LANGUAGE,
        highlights: tree_sitter_prisma::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "r", language: tree_sitter_r::LANGUAGE, highlights: tree_sitter_r::HIGHLIGHTS_QUERY },
    Grammar {
        name: "starlark",
        language: tree_sitter_starlark::LANGUAGE,
        highlights: tree_sitter_starlark::HIGHLIGHTS_QUERY,
    },
    Grammar { name: "xml", language: tree_sitter_xml::LANGUAGE_XML, highlights: tree_sitter_xml::XML_HIGHLIGHT_QUERY },
];

#[cfg(test)]
mod tests {
    use super::super::spans::highlight;
    use super::*;
    use crate::Colors;

    /// A piece of code, and the colour some of its words should be in, by the name of their role in `look::Colors`.
    struct Sample {
        language: &'static str,
        code: &'static str,
        words: &'static [(&'static str, &'static str)],
    }

    const SAMPLES: &[Sample] = &[
        Sample {
            language: "bicep",
            code: "// Where it runs\nparam location string = 'westus'\nresource site 'Microsoft.Web/sites@2022-03-01' = {\n  properties: { count: 2 }\n}\n",
            words: &[
                ("// Where", "code_comment"),
                ("param", "code_keyword"),
                ("string", "code_storage"),
                ("'westus'", "code_string"),
                ("site", "code_type"),
                ("2 }", "code_number"),
            ],
        },
        Sample {
            language: "dart",
            code: "// Greets\nclass Greeter {\n  void greet(int times) {\n    if (times > 0) print('Hi');\n  }\n}\n",
            words: &[
                ("// Greets", "code_comment"),
                ("class", "code_keyword"),
                ("Greeter", "code_type"),
                ("greet", "code_function"),
                ("'Hi'", "code_string"),
                ("0", "code_number"),
            ],
        },
        Sample {
            language: "dockerfile",
            code: "# Builds it\nFROM rust:1.80 AS build\nENV PORT=8080\n",
            words: &[("# Builds", "code_comment"), ("FROM", "code_keyword"), ("PORT", "code_variable")],
        },
        Sample {
            language: "elm",
            code: "-- Adds one\nmodule Main exposing (main)\nincrement n =\n    if n > 0 then n + 1 else 0\n",
            words: &[
                ("-- Adds", "code_comment"),
                ("module", "code_keyword"),
                ("increment", "code_function"),
                ("then", "code_keyword"),
                ("1", "code_number"),
            ],
        },
        Sample {
            language: "erlang",
            code: "% Adds one\n-module(counter).\ninc(N) when N > 0 -> N + 1;\ninc(_) -> \"none\".\n",
            words: &[
                ("% Adds", "code_comment"),
                ("module", "code_keyword"),
                ("inc", "code_function"),
                ("N", "code_variable"),
                ("\"none\"", "code_string"),
            ],
        },
        Sample {
            language: "gleam",
            code: "// Adds one\npub fn inc(n: Int) -> Int {\n  n + 1\n}\n",
            words: &[
                ("// Adds", "code_comment"),
                ("pub", "code_keyword"),
                ("inc", "code_function"),
                ("Int", "code_type"),
                ("1", "code_number"),
            ],
        },
        Sample {
            language: "graphql",
            code: "# Who it is\nquery Viewer($id: ID!) {\n  user(id: $id) { name @include(if: true) }\n}\n",
            words: &[
                ("# Who", "code_comment"),
                ("query", "code_keyword"),
                ("ID", "code_type"),
                ("name", "code_variable"),
                ("@include", "code_attribute"),
            ],
        },
        Sample {
            language: "haskell",
            code: "-- Adds one\nmodule Main where\ninc n = if n > 0 then n + 1 else 0\nmain = putStrLn \"done\"\n",
            words: &[
                ("-- Adds", "code_comment"),
                ("module", "code_keyword"),
                ("Main", "code_type"),
                ("if", "code_keyword"),
                ("putStrLn", "code_function"),
                ("\"done\"", "code_string"),
            ],
        },
        Sample {
            language: "hcl",
            code: "variable \"region\" {\n  type    = string\n  default = upper(var.zone) # Which one\n  count   = 2\n}\n",
            words: &[
                ("variable", "code_keyword"),
                ("\"region\"", "code_string"),
                ("type", "code_variable"),
                ("string", "code_storage"),
                ("upper", "code_function"),
                ("# Which", "code_comment"),
                ("2", "code_number"),
            ],
        },
        Sample {
            language: "ini",
            code: "; Settings\n[core]\neditor = vim\n",
            words: &[("; Settings", "code_comment"), ("core", "code_type"), ("editor", "code_variable")],
        },
        Sample {
            language: "jsonnet",
            code: "// Settings\nlocal port = 8080;\n{ name: 'web', up: if port > 0 then true else false }\n",
            words: &[
                ("// Settings", "code_comment"),
                ("local", "code_keyword"),
                ("8080", "code_number"),
                ("'web'", "code_string"),
                ("then", "code_keyword"),
            ],
        },
        Sample {
            language: "nix",
            code: "# A shell\nlet version = \"1.0\"; in\npkgs.mkShell { count = 2; }\n",
            words: &[
                ("# A shell", "code_comment"),
                ("let", "code_keyword"),
                ("\"1.0\"", "code_string"),
                ("mkShell", "code_function"),
                ("2", "code_number"),
            ],
        },
        Sample {
            language: "powershell",
            code: "# Lists them\nfunction Get-Items($Path) {\n  if ($Path) { Write-Host \"done\" }\n}\n",
            words: &[
                ("# Lists", "code_comment"),
                ("function", "code_keyword"),
                ("Get-Items", "code_function"),
                ("$Path", "code_variable"),
                ("\"done\"", "code_string"),
            ],
        },
        Sample {
            language: "prisma",
            code: "// Who signs in\nmodel User {\n  id Int @id\n}\n",
            words: &[
                ("// Who", "code_comment"),
                ("model", "code_keyword"),
                ("User", "code_type"),
                ("Int", "code_storage"),
                ("@id", "code_attribute"),
            ],
        },
        Sample {
            language: "r",
            code: "# Adds one\ninc <- function(n) {\n  if (n > 0) n + 1 else 0\n}\nprint(\"done\")\nx <- TRUE\n",
            words: &[
                ("# Adds", "code_comment"),
                ("inc", "code_function"),
                ("function", "code_keyword"),
                ("if", "code_keyword"),
                ("\"done\"", "code_string"),
                ("TRUE", "code_storage"),
            ],
        },
        Sample {
            language: "starlark",
            code: "# Builds it\nload(\"//:defs.bzl\", \"app\")\napp(\n    name = \"web\",\n    srcs = [] if True else [],\n)\n",
            words: &[
                ("# Builds", "code_comment"),
                ("load", "code_keyword"),
                ("app(", "code_function"),
                ("\"web\"", "code_string"),
                ("if", "code_keyword"),
                ("True", "code_storage"),
            ],
        },
        Sample {
            language: "xml",
            code: "<!-- A list -->\n<plist version=\"1.0\"><key>Name</key></plist>\n",
            words: &[
                ("<!-- A list -->", "code_comment"),
                ("plist", "code_storage"),
                ("version", "code_variable"),
                ("1.0", "code_string"),
            ],
        },
    ];

    #[test]
    fn each_language_s_words_are_in_the_colours_of_their_roles() {
        let colors = Colors::dark();
        let role = |name: &str| colors.roles().into_iter().find(|role| role.name == name).unwrap().color;
        for sample in SAMPLES {
            let spans = highlight(sample.language, sample.code);
            for (word, expected) in sample.words {
                let start = sample.code.find(word).unwrap();
                let color = spans.iter().find(|(range, _)| range.contains(&start)).and_then(|(_, style)| style.color);
                assert_eq!(color, Some(role(expected)), "{} in {}", word, sample.language);
            }
        }
    }

    #[test]
    fn every_grammar_has_a_sample() {
        for grammar in GRAMMARS {
            assert!(SAMPLES.iter().any(|sample| sample.language == grammar.name), "{}", grammar.name);
        }
    }
}
