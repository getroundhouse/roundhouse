use std::collections::HashSet;

use super::board::{Board, Question};
use super::each::{Options, options_of};
use super::node::{Node, Scene};
use super::walk::{Element, elements};
#[cfg(all(test, target_os = "macos"))]
use crate::catalog;
use crate::id::Id;
use crate::nearest::nearest;
use crate::refusal::{Place, Problem};

/// What a problem is about, so whatever put the board together can say where it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum About {
    Element(Id),
    /// Something that needn't have an ID, such as a note, by where it was written.
    Written(Place),
}

/// What's wrong with a board, each with what it's about: two elements with one ID, a note pinned to nothing, a second
/// rail, options that show `each` for different values, or a missing scene.
pub(crate) fn check(board: &Board) -> Vec<(About, Problem)> {
    let all = elements(board);
    let ids: Vec<&Id> = all.iter().filter_map(|walked| walked.element.id()).collect();
    let mut seen = HashSet::new();
    let mut problems: Vec<(About, Problem)> = ids
        .iter()
        .filter(|id| !seen.insert(**id))
        .map(|&id| (About::Element(id.clone()), Problem::DuplicateId(id.clone())))
        .collect();
    let mut listed = HashSet::new();
    let names: Vec<&str> = ids.iter().map(|id| id.as_str()).filter(|id| listed.insert(*id)).collect();
    let mut rails = 0;
    for walked in &all {
        if let Some(note) = walked.element.note() {
            let target = all.iter().find(|each| each.element.id() == Some(&note.on));
            let problem = match target {
                None => Some(nothing_with("note", &note.on, &names)),
                Some(each) if each.element.note().is_some() => Some(Problem::NotPinnable { on: note.on.clone() }),
                Some(_) => None,
            };
            problems.extend(problem.map(|problem| (About::Written(note.written), problem)));
        }
        match walked.element {
            Element::Question(question) => problems.extend(
                question_problems(question).into_iter().map(|problem| (About::Element(question.id.clone()), problem)),
            ),
            Element::Rail(rail) => {
                rails += 1;
                if rails > 1 {
                    problems.push((About::Written(rail.written), Problem::TwoRails));
                }
            }
            Element::Node(Node::Scene(scene)) => {
                let problem = scene_problem(scene);
                problems.extend(problem.map(|problem| (About::Written(scene.written), problem)));
            }
            Element::Section(_) | Element::Choice(_) | Element::Note(_) | Element::Arranged(_) | Element::Node(_) => {}
        }
    }
    problems
}

const SCENES: &str = include_str!(concat!(env!("OUT_DIR"), "/scenes.txt"));

fn scene_problem(scene: &Scene) -> Option<Problem> {
    if scene.window && scene.name.contains('/') {
        return Some(Problem::OnlyTheDesktops { name: scene.name.clone() });
    }
    if !SCENES.lines().any(|name| name == scene.name) {
        let nearest = nearest(&scene.name, SCENES.lines());
        return Some(Problem::NoSuchScene { name: scene.name.clone(), nearest });
    }
    None
}

/// Enough to choose between, and few enough to weigh side by side.
const OPTIONS: std::ops::RangeInclusive<usize> = 2..=4;

fn question_problems(question: &Question) -> Vec<Problem> {
    let options: Vec<&str> = question.options.iter().map(|choice| choice.id.as_str()).collect();
    let mut problems = Vec::new();
    if !OPTIONS.contains(&question.options.len()) {
        problems.push(Problem::OptionsOutOfRange { question: question.id.clone(), options: question.options.len() });
    }
    problems.extend(
        question
            .options
            .iter()
            .filter(|choice| choice.cost.is_none())
            .map(|choice| Problem::NoCost { option: choice.id.clone() }),
    );
    if let Options::OtherValues { option, values, first } = options_of(question) {
        problems.push(Problem::OptionForOtherValues { option: option.id.clone(), values, first });
    }
    match &question.recommend {
        None => problems.push(Problem::NoRecommendation { question: question.id.clone() }),
        Some(recommend) if !options.contains(&recommend.option.as_str()) => {
            problems.push(nothing_with("recommend", &recommend.option, &options));
        }
        Some(_) => {}
    }
    problems
}

/// `named_by` is the part that names the ID, such as `note`.
fn nothing_with(named_by: &'static str, id: &Id, names: &[&str]) -> Problem {
    let nearest = nearest(id.as_str(), names.iter().copied());
    Problem::NothingWithId { named_by, id: id.clone(), nearest }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn the_checker_knows_exactly_the_scenes_the_apps_can_draw() {
    let mut names: Vec<_> = catalog::names().collect();
    names.sort_unstable();
    assert_eq!(SCENES, names.join("\n"));
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn each_scene_has_a_unique_name_that_finds_it() {
    let mut seen = HashSet::new();
    for name in catalog::names() {
        match catalog::find(&name).unwrap() {
            catalog::Scene::Desktop(scene) => assert_eq!(name, scene.name()),
            catalog::Scene::Mobile(scene) => assert_eq!(name, format!("phone/{}", scene.name())),
        }
        assert!(seen.insert(name.clone()), "duplicate scene {name}");
    }
}
