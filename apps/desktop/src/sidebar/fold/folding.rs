use gpui_kit::{Pixels, px};

use super::super::{Heights, Line};
use crate::reorder::Arrangement;

/// Each line has its project's fold, which for a line above the first project is `Open`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(in super::super) enum Fold {
    #[default]
    Open,
    Opening,
    Closing,
    Collapsed,
}

impl Fold {
    pub(in super::super) fn of(collapsed: bool, on_their_way: bool) -> Self {
        match (collapsed, on_their_way) {
            (false, false) => Fold::Open,
            (false, true) => Fold::Opening,
            (true, true) => Fold::Closing,
            (true, false) => Fold::Collapsed,
        }
    }

    pub(in super::super) fn collapsed(self) -> bool {
        matches!(self, Fold::Closing | Fold::Collapsed)
    }

    pub(in super::super) fn moving(self) -> bool {
        matches!(self, Fold::Opening | Fold::Closing)
    }

    pub(in super::super) fn has_lines(self) -> bool {
        self != Fold::Collapsed
    }
}

pub(in super::super) fn folds(lines: &[Line], of: impl Fn(usize) -> Fold) -> Vec<Fold> {
    let mut fold = Fold::default();
    let own = |line: &Line| {
        match *line {
            Line::Automatic(_) => fold = Fold::default(),
            Line::Project(project) | Line::Section(project) => fold = of(project),
            Line::Workspace(_) | Line::Starting | Line::Creating(_) | Line::Empty(_) => {}
        }
        fold
    };
    lines.iter().map(own).collect()
}

pub(in super::super) fn rests(line: Line, fold: Fold) -> bool {
    !line.is_workspace() || !fold.collapsed()
}

#[derive(Clone, Copy)]
pub(in super::super) struct Drawn {
    pub(in super::super) line: Line,
    pub(in super::super) fold: Fold,
    pub(in super::super) top: Pixels,
    pub(in super::super) moving: bool,
    /// How much of a workspace's row shows while its project folds. `None` for a line that isn't cut off.
    pub(in super::super) cut: Option<Pixels>,
    /// For a project's row, how far out its workspaces are, from 0 to 1, which its chevron turns by.
    pub(in super::super) out: f32,
}

pub(in super::super) struct Laid {
    pub(in super::super) lines: Vec<Drawn>,
    pub(in super::super) end: Pixels,
    pub(in super::super) settled: Vec<usize>,
}

struct Folding {
    pub(super) next: Pixels,
    pub(super) edge: Pixels,
    pub(super) moving: bool,
}

/// A folding project's workspaces go by its row, since those on their way under it have no place to go to.
pub(in super::super) fn lay(lines: &[Line], folds: &[Fold], sent: &Arrangement, heights: Heights) -> Laid {
    let at = |resting: usize| sent.drawn[resting];
    let end = sent.drawn.len() - 1;
    let gap_below = |from: usize| lines.get(from + 1).map_or(px(0.0), |next| next.gap_before());
    let (mut drawn, mut settled) = (Vec::new(), Vec::new());
    // How many lines that rest came before this one.
    let (mut resting, mut folding) = (0, None);
    for (index, (&line, &fold)) in lines.iter().zip(folds).enumerate() {
        let (top, cut, moving) = match &mut folding {
            Some(Folding { next, edge, moving }) if line.is_workspace() => {
                let top = *next;
                *next += line.height(heights) + gap_below(index);
                (top, Some((*edge - top).clamp(px(0.0), line.height(heights))), *moving)
            }
            _ => (at(resting), None, sent.moving[resting]),
        };
        let mut out = 1.0;
        if !line.is_workspace() {
            folding = None;
        }
        if let Line::Project(project) | Line::Section(project) = line {
            let rows = lines[index + 1..].iter().take_while(|line| line.is_workspace()).count();
            let (after, last) = (resting + 1 + if fold.collapsed() { 0 } else { rows }, index + rows);
            // The space kept above what comes after, and where the rows start. Every row with the space between
            // them is what the fold covers.
            let (kept, under) = (gap_below(last), top + line.height(heights) + gap_below(index));
            let all = (index + 1..=last).map(|row| lines[row].height(heights) + gap_below(row)).sum::<Pixels>() - kept;
            let edge = at(after) - kept;
            out = match fold {
                Fold::Opening | Fold::Closing if all > px(0.0) => ((edge - under) / all).clamp(0.0, 1.0),
                Fold::Open | Fold::Opening => 1.0,
                Fold::Closing | Fold::Collapsed => 0.0,
            };
            folding = fold.moving().then_some(Folding { next: under, edge, moving });
            // Both, since what comes after can be on a different clock, as when a project above it was folded a
            // moment before, and the rows, which go by the project's row, would jump were they let go while it moved.
            if fold.moving() && !sent.moving[after] && !moving {
                settled.push(project);
            }
        }
        if rests(line, fold) {
            resting += 1;
        }
        drawn.push(Drawn { line, fold, top, moving, cut, out });
    }
    Laid { lines: drawn, end: at(end), settled }
}
