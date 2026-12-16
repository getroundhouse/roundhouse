//! Settings' Voice page: dictation, and, where this platform speaks, the speech conversation mode reads with.

use gpui_kit::assets::IconName as Lucide;

use super::{Body, Page, PageId};

pub(super) fn page() -> Page {
    let mut settings =
        vec![super::dictation_row::setting(), super::dictation_row::microphone(), super::dictation_row::language()];
    if dictation_ui::REACHES_OTHER_APPS {
        settings.push(super::dictation_row::elsewhere());
    }
    let possible = sound::Quieting::ALL.into_iter().filter(|how| how.is_possible());
    settings.extend(possible.map(super::dictation_row::quieting));
    settings.push(super::dictation_row::keeping());
    if conversation::SPEAKS {
        settings.extend([super::speech_row::setting(), super::speech_row::speed()]);
    }
    Page { id: PageId::Voice, name: "Voice".into(), icon: Lucide::AudioLines, body: Body::Settings(settings) }
}
