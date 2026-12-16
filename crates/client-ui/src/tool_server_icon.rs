//! Supplied artwork takes precedence, including on a CLI's own servers. Only saved addresses can fill gaps.
//! Neither a configurable name nor the worker's loopback proxy address identifies an integration.

use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    App, AppContext as _, Context, DevicePixels, Div, ObjectFit, ParentElement as _, RenderImage, Styled as _,
    StyledImage as _, SvgRenderer, Task, Window, img, px,
};
use image::{ImageFormat, ImageReader, Limits};
use look::{BuiltInIcon, IconSize, IconSizing as _};
use protocol::capability::setup::{BuiltInServer, ServerIcon};
use protocol::model::ToolServerUrl;

/// How to recognize a server when none of the artwork it supplied can be drawn.
#[derive(Clone, Copy)]
pub enum ToolServerIcon<'a> {
    BuiltIn(BuiltInServer),
    Saved(&'a ToolServerUrl),
    Unknown,
}

impl ToolServerIcon<'_> {
    pub fn draw(self, id: &str, icons: &Arc<[ServerIcon]>, window: &mut Window, cx: &mut App) -> Div {
        let width = IconSize::Large.size(window);
        let slot = h_flex().flex_none().size(width).justify_center();
        if !icons.is_empty() {
            let edge = gpui_kit::size(width, width).to_device_pixels(window.scale_factor()).width;
            let cache = window.use_keyed_state(format!("mcp-mark-{id}"), cx, |_, cx| Artwork::new(cx));
            if let Some(image) = cache.update(cx, |art, cx| art.picture(icons, edge, cx)) {
                return slot.child(img(image).size(width).object_fit(ObjectFit::Contain).flex_none());
            }
        }
        match self {
            Self::BuiltIn(BuiltInServer::Browser) => return slot.child(BuiltInIcon::BrowserWindow),
            Self::BuiltIn(BuiltInServer::Computer) => return slot.child(BuiltInIcon::Display),
            // The middle of the lowercase o beside the fan sits a point below the row's middle.
            Self::BuiltIn(BuiltInServer::Roundhouse) => return slot.top(px(1.0)).child(BuiltInIcon::TwoToneFan),
            Self::Saved(url) => {
                if let Some(icon) = look::integration_icon(url.as_str(), window, cx) {
                    return slot.child(icon);
                }
            }
            Self::Unknown | Self::BuiltIn(BuiltInServer::Unknown) => {}
        }
        slot.child(Icon::new(IconName::Plug).sized(IconSize::Large, window).text_color(look::colors(cx).text_faint))
    }
}

#[derive(Default)]
struct Artwork {
    icons: Arc<[ServerIcon]>,
    edge: DevicePixels,
    image: Option<Arc<RenderImage>>,
    task: Option<Task<()>>,
}

impl Artwork {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(Self::release).detach();
        Self::default()
    }

    fn release(&mut self, cx: &mut App) {
        if let Some(image) = self.image.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }

    fn picture(
        &mut self,
        icons: &Arc<[ServerIcon]>,
        edge: DevicePixels,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if self.edge == edge && self.icons == *icons {
            return self.image.clone();
        }
        self.release(cx);
        self.edge = edge;
        self.icons.clone_from(icons);
        let icons = icons.clone();
        let renderer = cx.svg_renderer();
        self.task = Some(cx.spawn(async move |this, cx| {
            let image = cx.background_spawn(async move { selected(&icons, edge, &renderer) }).await;
            let _ = this.update(cx, |art, cx| {
                art.image = image;
                cx.notify();
            });
        }));
        None
    }
}

fn selected(icons: &[ServerIcon], edge: DevicePixels, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let mut candidates = icons.iter().take(ServerIcon::MAX_COUNT).collect::<Vec<_>>();
    candidates.sort_by_key(|icon| preference(icon, edge));
    candidates.into_iter().find_map(|icon| decode(icon, edge, renderer))
}

fn preference(icon: &ServerIcon, edge: DevicePixels) -> (u8, u32) {
    let theme = match icon.theme.as_deref() {
        Some("dark") => 0,
        Some("light") => 2,
        _ => 1,
    };
    let distance = icon
        .sizes
        .iter()
        .filter_map(|size| {
            if size == "any" {
                return Some(0);
            }
            let (w, h) = size.split_once('x')?;
            Some(w.parse::<i32>().ok()?.max(h.parse().ok()?).abs_diff(edge.0))
        })
        .min()
        .unwrap_or(u32::MAX);
    (theme, distance)
}

fn decode(icon: &ServerIcon, edge: DevicePixels, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let bytes = icon.bytes()?;
    let format = match icon.mime_type()? {
        "image/svg+xml" => return image_view::Drawing::icon(&bytes, edge, renderer),
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::WebP,
        _ => return None,
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    Some(image_view::thumbnail(&reader.decode().ok()?, edge.0.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, size};
    use serde_json::json;

    use super::*;

    #[gpui_kit::test]
    fn a_broken_icon_leaves_the_next_best_fit_in_its_own_proportions(cx: &mut TestAppContext) {
        let renderer = cx.update(|cx| cx.svg_renderer());
        let vector = |height| {
            format!(
                r#"data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" width="32" height="{height}"><rect width="32" height="{height}"/></svg>"#
            )
        };
        let offered = ServerIcon::icons(&[
            json!({"src":vector(30),"theme":"light","sizes":["32x32"]}),
            json!({"src":vector(20),"theme":"dark","sizes":["128x128"]}),
            json!({"src":"data:image/png,broken","theme":"dark","sizes":["32x32"]}),
            json!({"src":vector(16),"theme":"dark","sizes":["any"]}),
        ]);
        let edge = DevicePixels(32);
        let picture = selected(&offered, edge, &renderer).unwrap();
        assert_eq!(picture.size(0), size(edge, DevicePixels(16)));
        assert!(selected(&offered[2..3], edge, &renderer).is_none());
    }
}
