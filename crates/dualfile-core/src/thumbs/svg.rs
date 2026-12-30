//! Conservative SVG subset: no resource references, CSS sheets or expansion graphs.
use image::DynamicImage;
use resvg::{tiny_skia, usvg};

pub(super) const MAX_DOCUMENT_BYTES: u64 = 256 << 10;
const MAX_NODES: u32 = 2048;
const MAX_DEPTH: usize = 32;
const MAX_GEOMETRY_BYTES: usize = 32 << 10;
const MAX_PATH_BYTES: usize = 4096;
const MAX_TRANSFORMS: usize = 8;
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
            entity_resolver: None,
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
    let mut path_bytes = 0usize;
    let mut opacities = 0usize;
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
        if node
            .namespaces()
            .any(|ns| ns.uri() != "http://www.w3.org/2000/svg")
            || node
                .ancestors()
                .filter(|n| n.attribute("transform").is_some())
                .count()
                > MAX_TRANSFORMS
        {
            return None;
        }
        if node != root && node.tag_name().name() == "svg" {
            return None;
        }
        for attr in node.attributes() {
            let value = attr.value();
            let lower = value.to_ascii_lowercase();
            if attr.namespace().is_some()
                || !matches!(
                    attr.name(),
                    "width"
                        | "height"
                        | "viewBox"
                        | "x"
                        | "y"
                        | "cx"
                        | "cy"
                        | "r"
                        | "rx"
                        | "ry"
                        | "x1"
                        | "y1"
                        | "x2"
                        | "y2"
                        | "points"
                        | "d"
                        | "fill"
                        | "fill-opacity"
                        | "fill-rule"
                        | "stroke"
                        | "stroke-width"
                        | "stroke-opacity"
                        | "stroke-linecap"
                        | "stroke-linejoin"
                        | "stroke-miterlimit"
                        | "stroke-dasharray"
                        | "stroke-dashoffset"
                        | "opacity"
                        | "transform"
                        | "version"
                        | "preserveAspectRatio"
                        | "id"
                )
                || lower.contains("url")
            {
                return None;
            }
            if attr.name() == "opacity" {
                opacities += 1;
                if opacities > 256 {
                    return None;
                }
            }
            if matches!(attr.name(), "d" | "points") {
                path_bytes = path_bytes.checked_add(value.len())?;
                if path_bytes > MAX_PATH_BYTES {
                    return None;
                }
            }
            if attr.name() == "transform" && value.matches('(').count() > MAX_TRANSFORMS {
                return None;
            }
            if attr.name() == "stroke-dasharray"
                && (value.len() > 256 || numbers.find_iter(value).count() > 32)
            {
                return None;
            }
            // Bound total path/transform work and every numeric coordinate before usvg.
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
        ..Default::default()
    };
    // Never load image data or files an SVG refers to.
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options, &resolvers).ok()?;
    let mut dash_work = 0.0;
    check_paths(tree.root(), &mut dash_work)?;
    let size = tree.size();
    if size.width() > MAX_COORDINATE as f32 || size.height() > MAX_COORDINATE as f32 {
        return None;
    }
    let scale = super::EDGE as f32 / size.width().max(size.height());
    if !scale.is_finite() {
        return None;
    }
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

// Control polygons bound curve lengths from above, before tiny-skia expands dashes.
fn check_paths(group: &usvg::Group, dash_work: &mut f64) -> Option<()> {
    for node in group.children() {
        let t = node.abs_transform();
        if [t.sx, t.sy, t.kx, t.ky, t.tx, t.ty]
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE as f32)
        {
            return None;
        }
        match node {
            usvg::Node::Group(g) => check_paths(g, dash_work)?,
            usvg::Node::Path(p) => {
                if let Some(dash) = p.stroke().and_then(|s| s.dasharray()) {
                    let smallest = dash.iter().copied().fold(f32::INFINITY, f32::min);
                    if smallest <= 0.0 || !smallest.is_finite() {
                        return None;
                    }
                    let mut current = tiny_skia::Point::from_xy(0.0, 0.0);
                    let mut start = current;
                    let mut length = 0.0f64;
                    for segment in p.data().segments() {
                        use tiny_skia::PathSegment::*;
                        let points: Vec<_> = match segment {
                            MoveTo(p) => {
                                current = p;
                                start = p;
                                vec![]
                            }
                            LineTo(p) => vec![p],
                            QuadTo(a, b) => vec![a, b],
                            CubicTo(a, b, c) => vec![a, b, c],
                            Close => vec![start],
                        };
                        for point in points {
                            length += f64::from(point.x - current.x)
                                .hypot(f64::from(point.y - current.y));
                            current = point;
                        }
                    }
                    *dash_work += length / f64::from(smallest);
                    if !dash_work.is_finite() || *dash_work > 4096.0 {
                        return None;
                    }
                }
            }
            _ => return None,
        }
    }
    Some(())
}
