//! Conservative SVG subset: no resource references, CSS sheets or expansion graphs.
use image::DynamicImage;
use resvg::{tiny_skia, usvg};

pub(super) const MAX_DOCUMENT_BYTES: u64 = 256 << 10;
const MAX_NODES: u32 = 2048;
const MAX_DEPTH: usize = 32;
const MAX_GEOMETRY_BYTES: usize = 32 << 10;
const MAX_COORDINATE: f64 = 16_384.0;

pub(super) fn render(data: &[u8]) -> Option<DynamicImage> {
    std::panic::catch_unwind(|| render_checked(data))
        .ok()
        .flatten()
}

fn render_checked(data: &[u8]) -> Option<DynamicImage> {
    if data.len() as u64 > MAX_DOCUMENT_BYTES {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    // Reject entities (including numeric references) and CSS escapes before interpretation.
    if text.contains(['&', '\\', '@']) {
        return None;
    }
    let doc = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_NODES,
        },
    )
    .ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg"
        || root.tag_name().namespace() != Some("http://www.w3.org/2000/svg")
    {
        return None;
    }
    let numbers =
        regex::Regex::new(r"[-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?").ok()?;
    let mut geometry = 0usize;
    for node in doc.descendants() {
        if node.ancestors().count() > MAX_DEPTH || node.is_pi() {
            return None;
        }
        if !node.is_element() {
            continue;
        }
        // No use/marker/pattern/filter/mask/image/foreignObject/script or style expansion.
        if node.tag_name().namespace() != Some("http://www.w3.org/2000/svg")
            || !matches!(
                node.tag_name().name(),
                "svg"
                    | "g"
                    | "defs"
                    | "path"
                    | "rect"
                    | "circle"
                    | "ellipse"
                    | "line"
                    | "polyline"
                    | "polygon"
                    | "title"
                    | "desc"
                    | "text"
                    | "tspan"
            )
        {
            return None;
        }
        if node != root && node.tag_name().name() == "svg" {
            return None;
        }
        for attr in node.attributes() {
            let value = attr.value();
            let lower = value.to_ascii_lowercase();
            if attr.name() == "href" || attr.name().starts_with("on") || lower.contains("url") {
                return None;
            }
            // Bound total path/transform/style work and every numeric coordinate before usvg.
            geometry = geometry.checked_add(value.len())?;
            if geometry > MAX_GEOMETRY_BYTES {
                return None;
            }
            for number in numbers.find_iter(value) {
                let n: f64 = number.as_str().parse().ok()?;
                if !n.is_finite() || n.abs() > MAX_COORDINATE {
                    return None;
                }
            }
        }
    }
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options).ok()?;
    let size = tree.size();
    if size.width() > MAX_COORDINATE as f32 || size.height() > MAX_COORDINATE as f32 {
        return None;
    }
    let scale = (super::EDGE as f32 / size.width().max(size.height())).min(1.0);
    let width = (size.width() * scale).ceil().clamp(1.0, super::EDGE as f32) as u32;
    let height = (size.height() * scale)
        .ceil()
        .clamp(1.0, super::EDGE as f32) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied RGBA; image expects straight alpha.
    let bytes = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let p = p.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect();
    Some(DynamicImage::ImageRgba8(image::RgbaImage::from_raw(
        width, height, bytes,
    )?))
}
