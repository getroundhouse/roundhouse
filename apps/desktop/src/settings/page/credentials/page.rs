use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Space};
use protocol::model::Project;

use super::super::project::Manage;
use super::super::roundhouse_link::PublicAddress;
use super::super::{Body, OfHub, Page, PageId, Within, git, layout};
use super::aws;

/// `address` is `None` on a hub that can't have a public address, or any AWS access through it.
pub(in crate::settings::page) fn page(project: &Project, hub: &OfHub, address: Option<&PublicAddress>) -> Page {
    let (project, records, address) = (project.clone(), hub.records.clone(), address.cloned());
    let (hub, manage) = (hub.asking.as_ref().map(|asking| asking.hub.clone()), hub.manage.clone());
    Page {
        id: PageId::Credentials(project.id.clone()),
        name: project.name.clone().into(),
        icon: Lucide::KeyRound,
        body: Body::Own {
            about: "Credentials GitHub account Hub default AWS IAM role Region Manual setup Identity provider Trust policy",
            draw: Box::new(move |within| {
                Credentials {
                    within: within.clone(),
                    project: project.clone(),
                    records: records.clone(),
                    hub: hub.clone(),
                    address: address.clone(),
                    manage: manage.clone(),
                }
                .into_any_element()
            }),
        },
    }
}

#[derive(IntoElement)]
struct Credentials {
    within: Within,
    project: Project,
    records: Snapshot,
    /// `None` while there's no hub to ask.
    hub: Option<Hub>,
    address: Option<PublicAddress>,
    manage: Manage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    GitHub,
    Aws,
}

impl RenderOnce for Credentials {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = format!("credentials-{}-{}", self.within.chosen.entity_id(), self.project.id);
        let chosen = window.use_keyed_state(key.clone(), cx, |_, _| Service::GitHub);
        let github = git::ProjectLogin::of(&self.project, &self.records, cx);
        // Read whichever tab shows, since a tab says when its service needs a look.
        let aws = self.address.and_then(|address| {
            aws::Access::read(&key, &self.within, &self.project.id, self.hub.is_some(), address, window, cx)
        });
        let showing = if aws.is_some() { *chosen.read(cx) } else { Service::GitHub };
        let tab = |id: &'static str, name: &'static str, service: Service, needs_a_look: bool| {
            let mark = Icon::new(Lucide::TriangleAlert).sized(IconSize::Small, window);
            let mark = needs_a_look.then(|| mark.text_color(look::colors(cx).warning));
            let (chosen, focus) = (chosen.clone(), self.within.focus.clone());
            let tab =
                look::tab(id, name, look::TabWidth::Fits).showing(showing == service).on_click(move |_, window, cx| {
                    // The other tab's fields go, and the keyboard with them.
                    window.focus(&focus, cx);
                    chosen.update(cx, |chosen, cx| {
                        *chosen = service;
                        cx.notify();
                    });
                });
            match mark {
                Some(mark) => tab.mark(mark).label(format!("{name}, needs attention")),
                None => tab,
            }
        };
        let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
            .child(tab("credentials-github", "GitHub", Service::GitHub, !github.works()))
            .children(aws.as_ref().map(|aws| tab("credentials-aws", "AWS", Service::Aws, aws.needs_a_look(cx))));
        let content = match (showing, aws) {
            (Service::Aws, Some(aws)) => aws.draw(&self.manage, window, cx),
            (Service::GitHub, _) | (Service::Aws, None) => {
                let within = self.within;
                let git = look::button("git-settings", ButtonKind::Outlined, ControlSize::Regular, "Git settings")
                    .on_click(move |_, window, cx| within.show_page(PageId::Git, window, cx));
                v_flex()
                    .gap(Space::Small)
                    .child(about("Agents push and open pull requests as this account.", window, cx).child(git))
                    .child(github.row(&self.project, self.hub.as_ref(), window, cx))
            }
        };
        layout::page(layout::FORM)
            .gap(Space::XLarge)
            .child(h_flex().child(layout::title("Credentials", window)))
            .child(tabs)
            .child(content)
    }
}

/// What the service gives agents, with room after it for how that's doing.
pub(super) fn about(words: &'static str, window: &Window, cx: &App) -> Div {
    let words = div().flex_1().min_w_0().text_color(look::colors(cx).text_muted).child(words);
    h_flex().min_h(ControlSize::Regular.height(window)).gap(Space::Large).child(words)
}
