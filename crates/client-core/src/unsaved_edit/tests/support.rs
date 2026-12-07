use std::collections::VecDeque;
use std::sync::Arc;

use patching::{Applied, Patch};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::FilePatched;

use crate::ClientError;
use crate::unsaved_edit::jobs::Save;
use crate::unsaved_edit::{Read, Step, Steps, Ticket, ToMerge, UnsavedEdit};

/// Why the file read isn't text, as the app words it.
pub(super) const NOT_TEXT: &str = "a.txt isn't text";

pub(super) const READ: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

/// `from` with its line `line`, counted from 0, made `to`.
pub(super) fn edited(from: &str, line: usize, to: &str) -> String {
    let mut lines: Vec<&str> = from.split_inclusive('\n').collect();
    let to = format!("{to}\n");
    lines[line] = &to;
    lines.concat()
}

/// What the worker makes of `save` against the file's `text`.
pub(super) fn applied(save: &Save, text: &str) -> Applied {
    Patch::read(&save.patch).expect("a patch the worker reads").apply(text, &save.made_from).expect("a patch that fits")
}

pub(super) fn read_only() -> Result<FilePatched, ClientError> {
    Err(ClientError::Api(ApiError::new(ErrorCode::InvalidRequest, "a.txt is read-only")))
}

/// What the steps came to, once each merge was made and given back at once, as a caller does off the main thread.
#[derive(Debug, Default)]
pub(super) struct Done {
    pub(super) saves: Vec<Save>,
    pub(super) reads: Vec<Ticket>,
    /// The texts the lines became, as each merge taken was put in.
    pub(super) put_in: Vec<String>,
    /// The steps that carry nothing, in order.
    said: Vec<Said>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    LetGo,
    Finished,
}

impl Done {
    pub(super) fn is_nothing(&self) -> bool {
        self.saves.is_empty() && self.reads.is_empty() && self.put_in.is_empty() && self.said.is_empty()
    }

    pub(super) fn lets_go(&self) -> bool {
        self.said.contains(&Said::LetGo)
    }

    pub(super) fn finishes(&self) -> bool {
        self.said.contains(&Said::Finished)
    }

    pub(super) fn save(mut self) -> Save {
        assert_eq!(self.saves.len(), 1, "one save: {self:?}");
        self.saves.remove(0)
    }

    pub(super) fn read(mut self) -> Ticket {
        assert_eq!(self.reads.len(), 1, "one read: {self:?}");
        self.reads.remove(0)
    }
}

pub(super) fn follow(edit: &mut UnsavedEdit, steps: Steps) -> Done {
    let mut done = Done::default();
    let mut steps: VecDeque<Step> = steps.into_iter().collect();
    while let Some(step) = steps.pop_front() {
        match step {
            Step::Save(save) => done.saves.push(save.made()),
            Step::Merge(merge) => {
                let made = merge.made();
                let text = made.merged().map(str::to_string);
                let landed = edit.merged(made);
                if landed.put_in {
                    done.put_in.push(text.expect("a merge put in is a text"));
                }
                steps.extend(landed.then);
            }
            Step::Read(ticket) => done.reads.push(ticket),
            Step::LetGo => done.said.push(Said::LetGo),
            Step::Finished => done.said.push(Said::Finished),
        }
    }
    done
}

/// The one merge the steps ask for, held rather than made, for what happens while it's made.
pub(super) fn held(steps: Steps) -> ToMerge {
    let mut merges = steps.into_iter().filter_map(|step| match step {
        Step::Merge(merge) => Some(merge),
        Step::Save(_) | Step::Read(_) | Step::LetGo | Step::Finished => None,
    });
    let merge = merges.next().expect("a merge");
    assert!(merges.next().is_none(), "one merge");
    merge
}

impl UnsavedEdit {
    pub(super) fn type_in(&mut self, text: &str) -> Done {
        let steps = self.typed(Arc::<str>::from(text));
        follow(self, steps)
    }

    /// The file read as asked for with `ticket`, and what was made of it, each merge given back at once.
    pub(super) fn read_as(&mut self, ticket: Ticket, text: Option<&str>) -> Done {
        let not_text = || Read::NotText(NOT_TEXT.to_string());
        let steps = self.read(ticket, text.map_or_else(not_text, |text| Read::Text(Arc::from(text), None)));
        follow(self, steps)
    }

    /// A read asked for now, while no save is out.
    pub(super) fn ask_to_read(&mut self) -> Ticket {
        let steps = self.read_again();
        follow(self, steps).read()
    }

    /// The file read now, as asked for now.
    pub(super) fn read_now(&mut self, text: &str) -> Done {
        let ticket = self.ask_to_read();
        self.read_as(ticket, Some(text))
    }

    pub(super) fn reply(&mut self, save: &Save, reply: Result<FilePatched, ClientError>) -> Done {
        let steps = self.saved(save.ticket, reply);
        follow(self, steps)
    }

    pub(super) fn texts(&self) -> (&str, &str) {
        (&self.read, &self.edited)
    }
}

/// `READ` with its second line typed as `TWO`, and that saved, the save out.
pub(super) fn saving_two() -> (UnsavedEdit, Save) {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing(), "nothing saved until asked");
    let steps = edit.keyboard_left();
    let save = follow(&mut edit, steps).save();
    (edit, save)
}
