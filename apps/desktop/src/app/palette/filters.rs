use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::h_flex;
use gpui_kit::{Anchor, App, Context, Div, ParentElement as _, Styled as _, WeakEntity, Window, div};
use look::{ButtonKind, ControlSize, Space};
use protocol::model::ProjectId;

use super::{Palette, Search};
use crate::home::{ArchiveFilter, archive_label};

#[derive(Clone)]
enum Filter {
    Project(Option<ProjectId>),
    Archive(ArchiveFilter),
}

impl Palette {
    pub(super) fn filters(&self, cx: &Context<Self>) -> Div {
        let current = self.project.clone();
        let name = current.as_ref().and_then(|id| self.records.project(id)).map_or("All projects", |p| p.name.as_str());
        let projects: Vec<_> = self.records.projects().iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        let this = cx.weak_entity();
        let project = look::button("palette-project", ButtonKind::Quiet, ControlSize::Small, name.to_owned())
            .icon(Lucide::Folder)
            .full_width()
            .menu(Anchor::TopRight, move |menu, _, _| {
                let all = item(&this, "All projects", current.is_none(), Filter::Project(None));
                projects.iter().fold(menu.scrolls().row(all).separator(), |menu, (id, name)| {
                    menu.row(item(&this, name, current.as_ref() == Some(id), Filter::Project(Some(id.clone()))))
                })
            });
        let current = self.archive;
        let this = cx.weak_entity();
        let archive = look::button("palette-archive", ButtonKind::Quiet, ControlSize::Small, archive_label(current))
            .icon(Lucide::Archive)
            .menu(Anchor::TopRight, move |menu, _, _| {
                ArchiveFilter::ALL.into_iter().fold(menu, |menu, scope| {
                    menu.row(item(&this, archive_label(scope), scope == current, Filter::Archive(scope)))
                })
            });
        h_flex().min_w_0().gap(Space::XSmall).child(div().min_w_0().child(project)).child(archive)
    }

    fn filter(&mut self, filter: &Filter, window: &mut Window, cx: &mut Context<Self>) {
        match filter {
            Filter::Project(id) => self.project.clone_from(id),
            Filter::Archive(scope) => self.archive = *scope,
        }
        self.refilter(cx);
        self.field.update(cx, |input, cx| input.focus(window, cx));
    }

    pub(super) fn refilter(&mut self, cx: &mut Context<Self>) {
        let mut keep = self.rows.get(self.at).cloned();
        if let Some(search) = &mut self.search {
            // The list stays empty until the hub replies, even if another filter changes first.
            *search = Search { keep: keep.take().or_else(|| search.keep.take()), ..Search::default() };
        }
        self.rebuild(keep.as_ref(), cx);
    }
}

fn item(this: &WeakEntity<Palette>, name: &str, checked: bool, filter: Filter) -> look::MenuRow {
    let this = this.clone();
    look::menu_row(name.to_owned()).chosen(checked).on_choose(move |window: &mut Window, cx: &mut App| {
        let _ = this.update(cx, |p, cx| p.filter(&filter, window, cx));
    })
}
