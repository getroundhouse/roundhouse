use gpui_kit::SharedString;
use gpui_kit::assets::IconName as Lucide;

use super::Undecided;

pub fn select(id: impl Into<SharedString>, icon: Lucide, chosen: impl Into<SharedString>) -> Undecided {
    let (id, chosen) = (id.into(), chosen.into());
    Undecided::new(move |window, cx| crate::select(id, icon, chosen, |menu, _, _| menu, window, cx))
}
