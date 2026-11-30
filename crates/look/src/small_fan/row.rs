//! One row of a small fan's dots, put on whole pixels. A dot's place is rounded to a whole pixel, which bends the row
//! out of its half circle, by more the smaller it is. So the row's radius moves a little from the rule's, to the one
//! whose dots land nearest a half circle's, turn as evenly from one to the next, and stay apart.

use std::f32::consts::PI;

use crate::fan::as_f32;
use crate::whole_pixels::whole;

/// How far a row's radius may move from the rule's, in pixels, and in what steps it's tried.
const STEPS: u8 = 12;
const STEP: f32 = 0.05;
/// How much better a radius further from the rule's has to score to be taken, so of equals the nearest is kept.
const BETTER: f32 = 0.001;
/// What a pair of neighbours with under a pixel clear between them costs a radius: more than any shape gains it, since
/// they run together into a line.
const TOUCHING: f32 = 100.0;
/// What uneven spacing costs, against uneven turning.
const SPACING: f32 = 4.0;

/// Where a row of `count` dots, each `dot` pixels wide, lands on whole pixels: each by how far its middle is from the
/// fan's, right and down, from the left end over the top to the right. Its radius is the best within reach of `ideal`,
/// the rule's, and no more than `room`, the furthest out a dot's middle fits.
pub(super) fn on_pixels(count: usize, ideal: f32, room: f32, dot: f32) -> Vec<(i16, i16)> {
    let score = |radius: f32| {
        let (dots, missed) = landed(count, radius);
        let score = missed + misshapen(&dots, radius, dot);
        (dots, score)
    };
    let (mut best, mut least) = score(ideal);
    for step in 1..=STEPS {
        let away = f32::from(step) * STEP;
        for radius in [ideal - away, ideal + away] {
            if radius > room {
                continue;
            }
            let (dots, scored) = score(radius);
            if scored < least - BETTER {
                (best, least) = (dots, scored);
            }
        }
    }
    best.into_iter().map(|(x, y)| (whole(x), whole(y))).collect()
}

/// A row of `count` dots `radius` out, each on the whole pixel nearest where the half circle puts it, and how far
/// they are from there in all, as the sum of the squares. The left half is placed and the right mirrors it, so
/// rounding can't make the two sides differ. A row has an odd count, so one dot is on the middle line.
fn landed(count: usize, radius: f32) -> (Vec<(f32, f32)>, f32) {
    let middle = (count - 1) / 2;
    let mut missed = 0.0;
    let mut dots: Vec<(f32, f32)> = (0..=middle)
        .map(|j| {
            let angle = PI * (as_f32(j) / as_f32(count - 1) - 1.0);
            let (x, y) = (radius * angle.cos(), radius * angle.sin());
            let on = if j == middle { (0.0, y.round()) } else { (x.round(), y.round()) };
            let off = (on.0 - x).powi(2) + (on.1 - y).powi(2);
            missed += if j == middle { off } else { 2.0 * off };
            on
        })
        .collect();
    let right: Vec<(f32, f32)> = dots[..middle].iter().rev().map(|(x, y)| (-x, *y)).collect();
    dots.extend(right);
    (dots, missed)
}

/// How far a row of dots on whole pixels is from a half circle's shape: how unevenly it turns from one dot to the
/// next, and how unevenly its dots are spaced, each against what a half circle of `radius` gives, and how many
/// neighbours touch.
fn misshapen(dots: &[(f32, f32)], radius: f32, dot: f32) -> f32 {
    let turn = PI / as_f32(dots.len() - 1);
    let space = 2.0 * radius * (turn / 2.0).sin();
    let steps: Vec<(f32, f32)> = dots.windows(2).map(|pair| (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1)).collect();
    let turning: f32 = steps
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let turned = (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1);
            ((turned - turn) / turn).powi(2)
        })
        .sum();
    let spacing: f32 = steps.iter().map(|step| ((step.0.hypot(step.1) - space) / space).powi(2)).sum();
    // With under a pixel clear between two dots' middles, less a dot's width, they read as one.
    let touching = steps.iter().filter(|step| step.0.hypot(step.1) < dot + 1.0).count();
    turning + SPACING * spacing + TOUCHING * as_f32(touching)
}
