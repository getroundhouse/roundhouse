use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{IconSizing as _, Region, Typeset as _};

use super::{Answer, Warning};

/// The body line is that much taller than the sign on each side, so this centres the sign on it.
const SIGN_DOWN: Pixels = px(2.0);

pub(crate) type OpenGit = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn sign(window: &Window, cx: &App) -> Icon {
    Icon::new(Lucide::TriangleAlert)
        .flex_none()
        .sized(look::IconSize::Regular, window)
        .text_color(look::colors(cx).warning)
}

pub(crate) fn drawn(warning: &Warning, open_git: &OpenGit, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    // Beside what's wrong, at its first line, so a second line starts where the first does.
    let wrong = h_flex()
        .items_start()
        .gap(look::Space::Small)
        .child(div().flex_none().pt(SIGN_DOWN).child(sign(window, cx)))
        .child(div().flex_1().min_w_0().emphasis().text_color(colors.warning).child(warning.wrong.clone()));
    let then = div().typeset(look::Type::Detail, window).text_color(colors.text_muted).child(warning.then.clone());
    // Borderless, as a banner's buttons are. The first sits out past its own room, so its words start where the
    // warning's do.
    let answers = warning.answers.iter().enumerate().map(|(at, answer)| {
        let button = button(answer, open_git);
        if at == 0 { button.stands_out(&[look::Side::Left]) } else { button }
    });
    // Wraps, since the header it can be opened from doesn't let its own words wrap.
    v_flex()
        .whitespace_normal()
        .gap(look::Space::XSmall)
        .child(wrong)
        .child(then)
        .child(h_flex().gap(look::Space::XSmall).children(answers))
        .into_any_element()
}

pub(crate) fn card(warnings: &[Warning], open_git: &OpenGit, window: &Window, cx: &App) -> AnyElement {
    let card = look::card(look::CardKind::Over, look::CardWidth::Regular).region(Region::WarningsCard);
    card.children(warnings.iter().map(|warning| drawn(warning, open_git, window, cx))).into_any_element()
}

fn button(answer: &Answer, open_git: &OpenGit) -> look::Button {
    let (kind, size) = (look::ButtonKind::Borderless, look::ControlSize::Small);
    match answer {
        Answer::OnGithub { label, page } => {
            let page = page.clone();
            look::button("warning-on-github", kind, size, *label)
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
