use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window};
use look::{IconSizing as _, Region};

use super::{Answer, Warning};

pub(crate) type OpenGit = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn sign(window: &Window, cx: &App) -> Icon {
    Icon::new(Lucide::TriangleAlert)
        .flex_none()
        .sized(look::IconSize::Regular, window)
        .text_color(look::colors(cx).warning)
}

pub(crate) fn drawn(warning: &Warning, open_git: &OpenGit, window: &Window, cx: &App) -> AnyElement {
    let answers = warning.answers.iter().enumerate().map(|(at, answer)| button(at, answer, open_git));
    client_ui::workspace_warning(warning.wrong.clone(), warning.then.clone(), warning.read.clone(), answers, window, cx)
        .into_any_element()
}

pub(crate) fn card(warnings: &[Warning], open_git: &OpenGit, window: &Window, cx: &App) -> AnyElement {
    let card = look::card(look::CardKind::Over, look::CardWidth::Regular).region(Region::WarningsCard);
    card.children(warnings.iter().map(|warning| drawn(warning, open_git, window, cx))).into_any_element()
}

fn button(at: usize, answer: &Answer, open_git: &OpenGit) -> look::Button {
    let (kind, size) = (look::ButtonKind::Borderless, look::ControlSize::Small);
    match answer {
        Answer::OnGithub { label, page } => {
            let page = page.clone();
            look::button(("warning-on-github", at), kind, size, *label)
                .icon(Lucide::ExternalLink)
                .on_click(move |_, _, cx| cx.open_url(&page))
        }
        Answer::OpenGit => {
            let open_git = open_git.clone();
            look::button("warning-open-git", kind, size, "Open Settings")
                .on_click(move |_, window, cx| open_git(window, cx))
        }
    }
}
