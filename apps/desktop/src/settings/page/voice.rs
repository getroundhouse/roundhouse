//! Settings' Voice page, shown only where `dictation::DICTATES`, so a platform dictation doesn't run on has no Voice page
//! rather than an empty one.

use gpui_kit::assets::IconName as Lucide;

use super::{Body, Page, PageId};

pub(super) fn page() -> Option<Page> {
    if !dictation::DICTATES {
        return None;
    }
    let mut settings = vec![super::dictation_row::setting(), super::dictation_row::language()];
    if dictation_ui::REACHES_OTHER_APPS {
        settings.push(super::dictation_row::elsewhere());
    }
    let possible = sound::Quieting::ALL.into_iter().filter(|how| how.is_possible());
    settings.extend(possible.map(super::dictation_row::quieting));
    settings.push(super::dictation_row::keeping());
    settings.extend([super::speech_row::setting(), super::speech_row::speed()]);
    Some(Page { id: PageId::Voice, name: "Voice", icon: Lucide::AudioLines, body: Body::Settings(settings) })
}
