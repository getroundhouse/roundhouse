// Changed in Roundhouse's copy of gpui-kit, as third_party/README.md lists.
#[cfg(feature = "gpui-fast")]
extern crate gpui_fast as gpui;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use gpui::{
    Context, InteractiveElement as _, IntoElement, Overflow, ParentElement as _, Render,
    StyleRefinement, Styled as _, TestAppContext, Window, div, px,
};
use gpui_base::{
    TextViewStyle,
    text::editor_host::{
        BlockNode, CODE_BLOCK_GROUP, FlowPosition, LinkMark, RenderContext, TableCellAt,
        parse_markdown,
    },
};

struct ExternalText {
    blocks: Vec<(u64, BlockNode)>,
    context: RenderContext,
}

impl Render for ExternalText {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks: Vec<_> = self.blocks.iter().map(|(_, block)| block).collect();
        // Inside the window's root, which fills the window, so its tests can
        // find the bounds of what it draws.
        div().child(div().debug_selector(|| "external-text".into()).children(
            self.blocks.iter().enumerate().map(|(ix, (id, block))| {
                block.render_with_id(
                    ("external-block", *id),
                    FlowPosition::at(&blocks, ix, ix + 1 == blocks.len()),
                    &self.context,
                    window,
                    cx,
                )
            }),
        ))
    }
}

/// Compile and render as an outside consumer: no private node/context access.
#[gpui::test]
fn external_host_uses_local_rendering_services(cx: &mut TestAppContext) {
    let highlights = Arc::new(AtomicUsize::new(0));
    let images = Arc::new(AtomicUsize::new(0));
    let context = RenderContext::new(TextViewStyle::default())
        .with_code_block_highlighter({
            let highlights = highlights.clone();
            move |block| {
                assert_eq!(block.lang().as_deref(), Some("rust"));
                highlights.fetch_add(1, Ordering::SeqCst);
                Vec::new()
            }
        })
        .with_image_source({
            let images = images.clone();
            move |uri| {
                images.fetch_add(1, Ordering::SeqCst);
                uri.clone().into()
            }
        })
        .on_link_click(|_, _, _, _| {})
        .with_link_reference(
            "target",
            LinkMark {
                url: "https://example.com".into(),
                ..Default::default()
            },
        );
    cx.update(gpui_base::init);
    let blocks = parse_markdown(
        "```rust\nfn main() {}\n```\n\n![image](test://image)\n\n[reference][target]\n\n[target]: https://example.com\n",
        Default::default(),
    )
    .unwrap();
    // Allocate identity once when importing this immutable fixture, not in render.
    let blocks = blocks
        .into_iter()
        .enumerate()
        .map(|(ix, block)| (ix as u64 + 100, block))
        .collect();
    let (_, vcx) = cx.add_window_view(move |_, _| ExternalText { blocks, context });
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(highlights.load(Ordering::SeqCst) > 0);
    assert!(images.load(Ordering::SeqCst) > 0);
}

/// A host's code block actions are drawn for each code block, one in a list
/// too, and given the block they're for.
#[gpui::test]
fn external_host_draws_code_block_actions(cx: &mut TestAppContext) {
    let drawn = Arc::new(Mutex::new(Vec::new()));
    let context = RenderContext::new(TextViewStyle::default()).with_code_block_actions({
        let drawn = drawn.clone();
        move |block, _, _| {
            drawn.lock().unwrap().push(block.code().trim().to_string());
            div()
                .invisible()
                .group_hover(CODE_BLOCK_GROUP, |this| this.visible())
                .child("Copy")
        }
    });
    cx.update(gpui_base::init);
    let blocks = parse_markdown(
        "```rust\ntop\n```\n\n1. Item\n\n   ```\n   nested\n   ```\n",
        Default::default(),
    )
    .unwrap();
    let blocks = blocks
        .into_iter()
        .enumerate()
        .map(|(ix, block)| (ix as u64, block))
        .collect();
    let (_, vcx) = cx.add_window_view(move |_, _| ExternalText { blocks, context });
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let mut drawn = drawn.lock().unwrap().clone();
    drawn.sort();
    drawn.dedup();
    assert_eq!(drawn, ["nested", "top"]);
}

/// A host's wrap is given the whole of each code block as it's drawn, with
/// actions or without, and scrolling or not, and the block it's for.
#[gpui::test]
fn external_host_wraps_each_code_block(cx: &mut TestAppContext) {
    cx.update(gpui_base::init);
    let mut scrolling = StyleRefinement::default();
    scrolling.overflow.y = Some(Overflow::Scroll);
    for (actions, style) in [
        (false, StyleRefinement::default()),
        (true, StyleRefinement::default()),
        (false, scrolling.clone()),
        (true, scrolling),
    ] {
        let wrapped = Arc::new(Mutex::new(Vec::new()));
        let context = RenderContext::new(TextViewStyle::default().with_code_block(style))
            .with_code_block_wrap({
                let wrapped = wrapped.clone();
                move |block, drawn, _, _| {
                    wrapped
                        .lock()
                        .unwrap()
                        .push(block.code().trim().to_string());
                    div().child(drawn).into_any_element()
                }
            });
        let context = if actions {
            context.with_code_block_actions(|_, _, _| div().child("Copy"))
        } else {
            context
        };
        let blocks = parse_markdown("```rust\ntop\n```\n\nAfter.\n", Default::default())
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(ix, block)| (ix as u64, block))
            .collect();
        let (_, vcx) = cx.add_window_view(move |_, _| ExternalText { blocks, context });
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let mut wrapped = wrapped.lock().unwrap().clone();
        wrapped.dedup();
        assert_eq!(wrapped, ["top"], "actions {actions}");
    }
}

/// A host's styles for a table's rows and cells are asked for each row and
/// each cell, header first, with the table they're in, and draw over the
/// table's own styles: a row or a cell it makes taller makes the table taller, and a
/// border it gives every row leaves its cells as they were.
#[gpui::test]
fn external_host_styles_each_table_row_and_cell(cx: &mut TestAppContext) {
    cx.update(gpui_base::init);
    let source = "| Key name | Does |\n|:-:|---|\n| a b | One |\n| c d | Two |\n";
    type Rows = fn(usize) -> Option<StyleRefinement>;
    type Cells = fn(TableCellAt) -> Option<StyleRefinement>;
    let height = |rows: Rows, cells: Cells, cx: &mut TestAppContext| {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let context = RenderContext::new(TextViewStyle::default())
            .with_table_row_style({
                let asked = asked.clone();
                move |table, row| {
                    asked
                        .lock()
                        .unwrap()
                        .push((table.headers.clone(), row, None));
                    rows(row)
                }
            })
            .with_table_cell_style({
                let asked = asked.clone();
                move |table, at| {
                    asked
                        .lock()
                        .unwrap()
                        .push((table.headers.clone(), at.row, Some(at.column)));
                    cells(at)
                }
            });
        let blocks = parse_markdown(source, Default::default())
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(ix, block)| (ix as u64, block))
            .collect();
        let (_, vcx) = cx.add_window_view(move |_, _| ExternalText { blocks, context });
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let height = vcx.debug_bounds("external-text").unwrap().size.height;
        let mut asked = asked.lock().unwrap().clone();
        asked.sort();
        asked.dedup();
        (height, asked)
    };
    fn tall() -> StyleRefinement {
        StyleRefinement::default().min_h(px(200.))
    }

    let (plain, asked) = height(|_| None, |_| None, cx);
    let (tall_row, _) = height(|row| (row == 1).then(tall), |_| None, cx);
    let (tall_cell, _) = height(
        |_| None,
        |at| (at == TableCellAt { row: 2, column: 1 }).then(tall),
        cx,
    );
    let (bordered, _) = height(
        |_| Some(StyleRefinement::default().border_l(px(60.))),
        |_| None,
        cx,
    );

    let headers = vec!["Key name".to_string(), "Does".to_string()];
    let parts: Vec<_> = (0..3)
        .flat_map(|row| [None, Some(0), Some(1)].map(|column| (headers.clone(), row, column)))
        .collect();
    assert_eq!(asked, parts);
    assert!(
        tall_row > plain + px(150.),
        "{tall_row:?} against {plain:?}"
    );
    assert!(
        tall_cell > plain + px(150.),
        "{tall_cell:?} against {plain:?}"
    );
    assert_eq!(bordered, plain);
}
