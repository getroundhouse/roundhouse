use std::collections::HashSet;

use super::board::{Board, Question};
use super::each::{Options, options_of};
use super::node::{Node, Screen};
use super::walk::{Element, elements};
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
/// rail, a question whose options don't add up or each show `each` for different values, or a screen that's none of
/// `screens`, the gallery's by name, and isn't from a build.
pub(crate) fn check(board: &Board, screens: &[String]) -> Vec<(About, Problem)> {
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
            Element::Node(Node::Screen(screen)) => {
                let problem = screen_problem(screen, screens);
                problems.extend(problem.map(|problem| (About::Written(screen.written), problem)));
            }
            Element::Section(_) | Element::Choice(_) | Element::Note(_) | Element::Arranged(_) | Element::Node(_) => {}
        }
    }
    problems
}

/// A screen is one of the gallery's by name, unless it's from a build, which may be what adds it. Only the desktop's
/// gallery draws a window or a build.
fn screen_problem(screen: &Screen, screens: &[String]) -> Option<Problem> {
    if !screen.drawn.approved() && screen.name.contains('/') {
        return Some(Problem::OnlyTheDesktops { name: screen.name.clone() });
    }
    if screen.drawn.built.is_some() || screens.contains(&screen.name) {
        return None;
    }
    let nearest = nearest(&screen.name, screens.iter().map(String::as_str));
    Some(Problem::NoSuchScreen { name: screen.name.clone(), nearest })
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
