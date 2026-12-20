//! The palette remembers every workspace the window leaves. Only navigation changes Back and Forward.

use protocol::model::WorkspaceId;

/// Limit each list so a long day's history doesn't grow without end.
const KEPT: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct Selection {
    showing: Option<WorkspaceId>,
    back: Vec<WorkspaceId>,
    forward: Vec<WorkspaceId>,
    recent: Vec<WorkspaceId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Back,
    Forward,
}

impl Selection {
    pub(crate) fn workspace(&self) -> Option<&WorkspaceId> {
        self.showing.as_ref()
    }

    /// Each workspace once, most recently left last.
    pub(super) fn recent(&self) -> &[WorkspaceId] {
        &self.recent
    }

    fn show(&mut self, to: Option<WorkspaceId>) {
        if let Some(left) = std::mem::replace(&mut self.showing, to) {
            self.recent.retain(|id| id != &left);
            push(&mut self.recent, left);
        }
    }

    /// What Back had come back from is forgotten, as a browser forgets it once a link is followed.
    pub(crate) fn choose(&mut self, to: WorkspaceId) {
        if self.showing.as_ref() == Some(&to) {
            return;
        }
        if let Some(from) = &self.showing {
            push(&mut self.back, from.clone());
        }
        self.forward.clear();
        self.show(Some(to));
    }

    /// An automatic switch leaves Back and Forward where they were.
    pub(crate) fn fall_back(&mut self, to: Option<WorkspaceId>) {
        if self.showing != to {
            self.show(to);
        }
    }

    /// Those passed over are forgotten, as they can't be shown, such as one archived since.
    pub(crate) fn go(&mut self, way: Way, can_show: impl Fn(&WorkspaceId) -> bool) -> bool {
        let (from, to) = match way {
            Way::Back => (&mut self.back, &mut self.forward),
            Way::Forward => (&mut self.forward, &mut self.back),
        };
        while let Some(id) = from.pop() {
            if can_go_to(&id, self.showing.as_ref(), &can_show) {
                if let Some(left) = &self.showing {
                    push(to, left.clone());
                }
                self.show(Some(id));
                return true;
            }
        }
        false
    }

    pub(crate) fn can_go(&self, way: Way, can_show: impl Fn(&WorkspaceId) -> bool) -> bool {
        let stack = match way {
            Way::Back => &self.back,
            Way::Forward => &self.forward,
        };
        stack.iter().any(|id| can_go_to(id, self.showing.as_ref(), &can_show))
    }
}

/// Whether the app can go to `id`: one it can show, and not what shows already, which a workspace passed over can leave
/// next in line.
fn can_go_to(id: &WorkspaceId, showing: Option<&WorkspaceId>, can_show: impl Fn(&WorkspaceId) -> bool) -> bool {
    Some(id) != showing && can_show(id)
}

fn push(stack: &mut Vec<WorkspaceId>, id: WorkspaceId) {
    if stack.last() == Some(&id) {
        return;
    }
    stack.push(id);
    if stack.len() > KEPT {
        stack.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> WorkspaceId {
        WorkspaceId::from(name)
    }

    fn chosen(names: &[&str]) -> Selection {
        let mut selection = Selection::default();
        for name in names {
            selection.choose(id(name));
        }
        selection
    }

    fn went(selection: &mut Selection, way: Way) -> Option<WorkspaceId> {
        selection.go(way, |_| true).then(|| selection.workspace().cloned()).flatten()
    }

    #[test]
    fn back_and_forward_go_through_what_was_chosen_in_the_order_it_was() {
        let mut selection = chosen(&["a", "b", "c"]);
        assert!(!selection.can_go(Way::Forward, |_| true), "nothing to go forward to yet");

        for (way, to) in [(Way::Back, "b"), (Way::Back, "a"), (Way::Forward, "b"), (Way::Forward, "c")] {
            assert_eq!(went(&mut selection, way), Some(id(to)), "{way:?}");
        }
        assert_eq!(went(&mut selection, Way::Forward), None, "the end, rather than round to the start");
        assert_eq!(selection.workspace(), Some(&id("c")));
    }

    #[test]
    fn choosing_after_going_back_forgets_what_back_came_back_from() {
        let mut selection = chosen(&["a", "b", "c"]);
        went(&mut selection, Way::Back);

        selection.choose(id("d"));

        assert!(!selection.can_go(Way::Forward, |_| true), "c is forgotten");
        assert_eq!(went(&mut selection, Way::Back), Some(id("b")));
        went(&mut selection, Way::Back);
        selection.fall_back(None);
        selection.choose(id("e"));
        assert!(!selection.can_go(Way::Forward, |_| true), "with nothing selected too");
    }

    #[test]
    fn choosing_the_workspace_selected_isnt_a_step() {
        let mut selection = chosen(&["a", "b", "b"]);

        assert_eq!(selection.recent(), [id("a")]);
        assert_eq!(went(&mut selection, Way::Back), Some(id("a")));
        assert_eq!(went(&mut selection, Way::Back), None);
    }

    #[test]
    fn falling_back_remembers_the_workspace_left_without_changing_back_or_forward() {
        let mut selection = chosen(&["a", "b", "c"]);
        went(&mut selection, Way::Back);

        selection.fall_back(Some(id("d")));

        assert_eq!(selection.recent(), [id("a"), id("c"), id("b")]);
        assert_eq!(went(&mut selection, Way::Back), Some(id("a")));
        assert_eq!(went(&mut selection, Way::Forward), Some(id("d")));
        assert_eq!(went(&mut selection, Way::Forward), Some(id("c")));
    }

    #[test]
    fn leaving_the_last_workspace_remembers_it_even_with_nothing_to_show() {
        let mut selection = Selection::default();
        selection.fall_back(Some(id("a")));
        selection.fall_back(Some(id("a")));
        assert!(selection.recent().is_empty());

        selection.fall_back(None);

        assert_eq!(selection.recent(), [id("a")]);
    }

    #[test]
    fn what_cant_be_shown_is_passed_over_and_forgotten() {
        let mut selection = chosen(&["a", "b", "a", "c"]);
        let not_a = |id: &WorkspaceId| *id != WorkspaceId::from("a");

        assert!(selection.go(Way::Back, not_a));
        assert_eq!(selection.workspace(), Some(&id("b")), "past a");
        assert!(!selection.can_go(Way::Back, not_a), "nor the a before it");
        assert_eq!(went(&mut selection, Way::Forward), Some(id("c")), "and c is ahead");

        let mut selection = chosen(&["a", "b", "a"]);
        let not_b = |id: &WorkspaceId| *id != WorkspaceId::from("b");
        assert!(!selection.go(Way::Back, not_b), "past b is a, which is selected");
    }

    #[test]
    fn only_the_latest_are_kept() {
        let names: Vec<String> = (0..=KEPT + 1).map(|n| n.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut selection = chosen(&names);

        let mut steps = 0;
        while went(&mut selection, Way::Back).is_some() {
            steps += 1;
        }
        assert_eq!((steps, selection.workspace()), (KEPT, Some(&id("1"))), "the first is forgotten");
    }
}
