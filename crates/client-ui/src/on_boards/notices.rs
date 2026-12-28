//! What the sidebar keeps when an archive fails and the toast goes away.

use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _};
use look::on_boards::Undecided;
use look::{LineText, Signal, Space, Work};

use crate::sidebar::{WorkspaceRow, archive_warning, archiving};

#[derive(Clone, Copy, Debug)]
pub enum ArchiveStage {
    Archiving,
    Failed,
    Archived,
}

pub fn archive_rows(stage: ArchiveStage) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = look::colors(cx);
        let text = LineText::new(window, cx);
        let row = |name: &'static str, selected, end| {
            WorkspaceRow {
                id: name.into(),
                name: name.into(),
                project: None,
                mark: (if selected { Signal::Working } else { Signal::Idle }, Work::NoPr),
                needs_a_look: name == "cedar",
                selected,
                end,
            }
            .draw(&text, cx)
        };
        let alder = match stage {
            ArchiveStage::Archiving => Some(row("alder", false, Some(archiving(window, cx).into_any_element()))),
            ArchiveStage::Failed => {
                let warning = archive_warning("archive-warning", "alder", window, cx);
                Some(row("alder", false, Some(warning.into_any_element())))
            }
            ArchiveStage::Archived => None,
        };
        v_flex()
            .w_full()
            .bg(c.sidebar)
            .p(Space::Small)
            .gap(Space::XSmall)
            .child(row("aspen", true, None))
            .child(row("cedar", false, None))
            .child(row("birch", false, None))
            .children(alder)
            .into_any_element()
    })
}
