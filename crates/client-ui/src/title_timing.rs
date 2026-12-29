use gpui_kit::App;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleTiming {
    FirstPrompt,
    KeepUpToDate,
}

impl TitleTiming {
    pub const NAME: &str = "Automatic titles";

    pub fn for_updates(keep_up_to_date: bool) -> Self {
        if keep_up_to_date { Self::KeepUpToDate } else { Self::FirstPrompt }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::FirstPrompt => "Name each workspace and chat from its first prompt.",
            Self::KeepUpToDate => "Update workspace and chat titles as the work changes.",
        }
    }

    pub fn control(self, select: impl Fn(bool, &mut App) + Clone + 'static) -> look::Switch {
        let first = select.clone();
        look::switch(look::SwitchKind::Tracked)
            .words("first-prompt", "First prompt only", self == Self::FirstPrompt, move |_, cx| first(false, cx))
            .words("keep-up-to-date", "Keep up to date", self == Self::KeepUpToDate, move |_, cx| select(true, cx))
    }
}
