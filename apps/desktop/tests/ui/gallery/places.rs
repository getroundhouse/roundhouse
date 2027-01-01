//! Where a sheet draws each name in its picture, so the design system's page can cut each name out of the picture and
//! show it beside its row of the spec's table. They're kept beside the picture, as `docs/spec/screens/NAME.json`, and
//! checked and accepted with it.

#![cfg(test)]

use std::collections::BTreeMap;

use desktop_scenes::to_pixels;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, Window};
use serde::Serialize;
use spec_screens::{DESKTOP, UPDATE};

pub(crate) fn id(kind: &str, name: &str) -> ElementId {
    ElementId::Name(format!("{kind}::{name}").into())
}

/// Where each name is drawn, by the type that gives it, as the spec's table of them names the type, then by the name.
#[derive(Default)]
pub(crate) struct Places {
    found: BTreeMap<&'static str, BTreeMap<String, Place>>,
    missing: Vec<String>,
}

#[derive(Serialize)]
struct Place {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Places {
    /// `named` pairs a type with the names that go with it, such as `look::Space` and `["XSmall", "Small"]`.
    pub(crate) fn of(window: &Window, named: &[(&'static str, &[String])]) -> Self {
        let scale = window.scale_factor();
        let to = |points: gpui_kit::Pixels| to_pixels(f32::from(points), scale);
        let mut places = Places::default();
        for &(kind, names) in named {
            for name in names {
                let Some(found) = window.try_find(id(kind, name)) else {
                    places.missing.push(format!("{kind}::{name}"));
                    continue;
                };
                let bounds = found.bounds();
                let (x, y) = (to(bounds.left()), to(bounds.top()));
                let place = Place { x, y, width: to(bounds.right()) - x, height: to(bounds.bottom()) - y };
                places.found.entry(kind).or_default().insert(name.clone(), place);
            }
        }
        places
    }

    /// Compares where `sheet` draws each name with its approved file, and gives any problems. With [`UPDATE`] set, the
    /// places are accepted instead of compared, as the sheet's picture is.
    pub(crate) fn look_at(&self, sheet: &str) -> Vec<String> {
        let mut problems: Vec<String> =
            self.missing.iter().map(|name| format!("{sheet} doesn't draw {name} with its ID")).collect();
        let written = serde_json::to_string_pretty(&self.found).unwrap() + "\n";
        let path = DESKTOP.beside(&format!("{sheet}.json"));
        if std::env::var_os(UPDATE).is_some() {
            std::fs::write(&path, written).unwrap();
        } else {
            match std::fs::read_to_string(&path) {
                Ok(approved) if approved == written => {}
                Ok(_) => problems.push(format!("where {sheet} draws each name no longer matches {sheet}.json")),
                Err(_) => problems.push(format!("{sheet} has no {sheet}.json for where it draws each name")),
            }
        }
        problems
    }
}
