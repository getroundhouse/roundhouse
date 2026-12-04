use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::TextViewDefaults;
use gpui_kit::base::text::editor_host::{BlockNode, FlowPosition, LeafGeometry, RenderContext, collect_leaf_geometry};
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, Styled as _, Window, div, px, size,
};

use super::code_blocks;
use super::dimming::Dimmed;
use super::parsing::Apart;
use super::{Draws, Leaf, Parsed, Style, TextAt, TextKey, Texts};
use crate::find::Marks;
use crate::reveal::Wanted;
use crate::selection::{Geometry, Selection};

pub(super) struct ProseElement {
    pub(super) known: TextKey,
    pub(super) at: TextAt,
    pub(super) area: Option<ElementId>,
    pub(super) style: Style,
    pub(super) flow: Option<FlowPosition>,
    /// `None` until it's parsed on another thread.
    pub(super) text: Option<Rc<Parsed>>,
    pub(super) apart: Option<Apart>,
    pub(super) marks: Vec<Marks>,
    pub(super) marked: Option<super::Marked>,
    pub(super) dimmed: Option<Dimmed>,
    pub(super) draws: Option<Draws>,
    pub(super) texts: Texts,
    pub(super) selection: Selection,
}

impl Element for ProseElement {
    type RequestLayoutState = (AnyElement, Hsla);
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.known.0.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut context = self
            .style
            .apply(code_blocks::with_actions(RenderContext::from_app(cx).on_link_click(self.selection.on_link())));
        if let Some(Draws { plugins, resolver, images, references }) = self.draws.take() {
            if let Some(resolver) = resolver {
                context = context.with_image_source(resolver);
            }
            if images || references {
                context = context.with_markdown_extensions(Arc::new(plugins));
            }
        }
        // In the colour of what it's in, such as a thought's muted one, as the kit's text view is, since the kit's
        // defaults have it follow that. The kit draws its other colours otherwise on a surface whose text is far
        // lighter or darker than the surface, which none of the transcript's is, so only the colour is followed.
        let color = window.text_style().color;
        let follows = cx.try_global::<TextViewDefaults>().is_some_and(TextViewDefaults::inherit_text_color);
        if follows && color != context.style().foreground() {
            let style = context.style().clone().with_foreground(color);
            context = context.with_style(style);
        }
        if let Some(marked) = &self.marked {
            let (rows, cells) = (marked.rows.clone(), marked.cells.clone());
            context =
                context.with_table_row_style(move |_, row| rows(row)).with_table_cell_style(move |_, at| cells(at));
            for (leaf, styles) in marked.styles.iter() {
                context = context.with_range_styles(*leaf, styles.clone());
            }
        }
        if let Some(parsed) = &self.text {
            for (identifier, link) in &parsed.links {
                context = context.with_link_reference(identifier.clone(), link.clone());
            }
            if let Some(dimmed) = self.dimmed {
                let faint = look::colors(cx).text_faint;
                for (leaf, range) in dimmed.ranges(&parsed.leaves) {
                    context = context.with_foreground_ranges(leaf, vec![(range, faint)]);
                }
            }
        }
        let style = context.style();
        let mut element = match &self.text {
            Some(parsed) => div()
                .w_full()
                .text_color(style.foreground())
                .child(div().children(blocks(&parsed.blocks, self.flow, &context, window, cx)))
                .into_any_element(),
            None => div().into_any_element(),
        };
        if let Some(apart) = self.apart.take() {
            self.texts.parse_apart(self.known.clone(), apart, cx);
        }
        (element.request_layout(window, cx), (element, style.selection()))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (element, selection_color): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let Some(parsed) = &self.text else {
            element.prepaint(window, cx);
            return hitbox;
        };
        // What it's marked with first, then what's found, so what's selected is drawn over both.
        let mut behind: HashMap<u64, Vec<(std::ops::Range<usize>, Hsla)>> = HashMap::new();
        for (leaf, range, color) in self.marked.iter().flat_map(|marked| marked.behind.iter()) {
            behind.entry(*leaf).or_default().push((range.clone(), *color));
        }
        for (leaf, marks) in (0u64..).zip(&self.marks).filter(|(_, marks)| !marks.is_empty()) {
            behind.entry(leaf).or_default().extend(marks.backgrounds());
        }
        for (leaf, range) in self.selection.selected_in(self.at, parsed.leaves.iter().map(Leaf::shows)) {
            behind.entry(leaf).or_default().push((range, *selection_color));
        }
        let (_, leaves) = collect_leaf_geometry(behind, || element.prepaint(window, cx));
        self.reveal(&leaves);
        // What shows of it, which an area that scrolls it, or the list, can cut short.
        let shows = bounds.intersect(&window.content_mask().bounds);
        let leaves = leaves.into_iter().map(|(leaf, geometry)| (leaf, Geometry::Markdown(geometry)));
        self.selection.drawn(self.known.clone(), self.at, shows, self.area.clone(), leaves);
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (element, _): &mut Self::RequestLayoutState,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Before the text sets its pointers, so a link's pointer wins.
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        element.paint(window, cx);
    }
}

impl ProseElement {
    fn reveal(&self, leaves: &HashMap<u64, LeafGeometry>) {
        let here = (0u64..).zip(&self.marks).find_map(|(leaf, marks)| Some((leaf, marks.here()?, marks.reveal()?)));
        let Some((leaf, range, reveal)) = here else { return };
        let Some(geometry) = leaves.get(&leaf) else { return };
        let at = geometry.position_for_index(range.start);
        let at = Bounds::new(at, size(px(1.), geometry.line_height()));
        reveal.drawn_at(Wanted::Match, at, self.area.clone());
    }
}

/// Each is known by its place among them, since where the kit's parser says a block is in a text that went on counts
/// from where it was parsed again from.
fn blocks(
    blocks: &[BlockNode],
    flow: Option<FlowPosition>,
    context: &RenderContext,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let all: Vec<&BlockNode> = blocks.iter().collect();
    let last = all.len().saturating_sub(1);
    let one = all.len() == 1;
    (blocks.iter().enumerate())
        .map(|(ix, block)| {
            let at = flow.filter(|_| one).unwrap_or_else(|| FlowPosition::at(&all, ix, ix == last));
            block.render_with_id(("block", ix), at, context, window, cx)
        })
        .collect()
}
