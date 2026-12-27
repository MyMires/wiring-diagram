use std::{
    borrow::Cow,
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use anyhow::{Context, Result, bail, ensure};
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, TextStr};
use svg2pdf::{ConversionOptions, usvg};

use crate::library::{
    Anchor, Asset, Photo, SIDES, Side, Template, TerminalLead, photo_point, string,
};
use crate::project::{Device, Plan, SheetPhoto};

#[path = "grouped_drawing.rs"]
mod grouped;
use grouped::{GroupSide, inline_part, lead_orientation};

const FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSansCJKsc-Regular.otf");
const EXTRA_FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSans-Regular.ttf");
const FONT_NAME: &str = "Noto Sans CJK SC";
const LABEL_LINE_HEIGHT: f32 = 1.448;
const PAGE: (f32, f32) = (842.0, 595.0);
const INK: &str = "#17293b";
const MUTED: &str = "#4f6378";
const RULE: &str = "#bfcdd6";
const ACCENT: &str = "#1c5c94";
const COMPONENT_SCALE: f32 = 0.4;
const WIRE_WIDTH: f32 = 1.05;
const TERMINAL_JOIN_OVERLAP: f32 = 0.25;
const COMPONENT_FONT: f32 = 9.0;
const COMPONENT_BASELINE: f32 = 7.0;

type Point = (f32, f32);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy)]
struct Box2 {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Box2 {
    fn right(self) -> f32 {
        self.x + self.w
    }
    fn bottom(self) -> f32 {
        self.y + self.h
    }
    fn contains(self, other: Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }
    fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

fn font() -> &'static ttf_parser::Face<'static> {
    static FONT: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    FONT.get_or_init(|| ttf_parser::Face::parse(FONT_BYTES, 0).expect("embedded Noto Sans font"))
}

// Mirror usvg's fallback order when measuring labels and checking glyph coverage.
fn glyph(c: char) -> Option<(&'static ttf_parser::Face<'static>, ttf_parser::GlyphId)> {
    static EXTRA: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    if let Some(id) = font().glyph_index(c) {
        return Some((font(), id));
    }
    let extra = EXTRA.get_or_init(|| {
        let face = ttf_parser::Face::parse(EXTRA_FONT_BYTES, 0).expect("embedded Noto Sans font");
        // Both fonts use the same units for advances and vertical bounds.
        assert_eq!(face.units_per_em(), font().units_per_em());
        face
    });
    extra.glyph_index(c).map(|id| (extra, id))
}

fn width(text: &str, size: f32) -> f32 {
    let units = font().units_per_em();
    let advance: u32 = text
        .chars()
        .map(|c| {
            glyph(c)
                .and_then(|(face, id)| face.glyph_hor_advance(id))
                .unwrap_or(units) as u32
        })
        .sum();
    advance as f32 / f32::from(units) * size
}

fn text_vertical_metrics(text: &str) -> (i16, i16) {
    let face = font();
    let bounds = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .filter_map(|c| {
            let (face, id) = glyph(c)?;
            face.glyph_bounding_box(id)
        })
        .fold(None, |extents, bounds| {
            let (low, high) = extents.unwrap_or((bounds.y_min, bounds.y_max));
            Some((low.min(bounds.y_min), high.max(bounds.y_max)))
        });
    bounds.unwrap_or((face.descender(), face.ascender()))
}

fn center_to_baseline(text: &str, size: f32) -> f32 {
    let (low, high) = text_vertical_metrics(text);
    (f32::from(low) + f32::from(high)) * size / (2.0 * f32::from(font().units_per_em()))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[derive(Default)]
struct Canvas(String);

impl Canvas {
    fn text(&mut self, (x, y): Point, value: &str, size: f32, color: &str, align: Align) {
        let anchor = match align {
            Align::Start => "start",
            Align::Middle => "middle",
            Align::End => "end",
        };
        let value = escaped(value);
        write!(self.0, r#"<text xml:space="preserve" x="{x}" y="{y}" font-family="{FONT_NAME}" font-size="{size}" fill="{color}" text-anchor="{anchor}">{value}</text>"#).unwrap();
    }

    fn line(&mut self, (x1, y1): Point, (x2, y2): Point, color: &str, width: f32) {
        write!(self.0, r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{color}" stroke-width="{width}"/>"#).unwrap();
    }

    fn wire(&mut self, (x, y): Point, (ex, ey): Point, (tx, ty): Point, color: &str) {
        write!(self.0, r#"<polyline points="{x},{y} {ex},{ey} {tx},{ty}" fill="none" stroke="{color}" stroke-width="{WIRE_WIDTH}"/>"#).unwrap();
    }

    fn terminal_wires(
        &mut self,
        leads: &[TerminalLead],
        position: impl Fn(Point) -> Point,
        color: &str,
    ) {
        for &[port, body] in leads {
            let ((x, y), end) = (position(port), position(body));
            let (dx, dy) = (x - end.0, y - end.1);
            let length = dx.hypot(dy);
            if length > 0.0 {
                let overlap = TERMINAL_JOIN_OVERLAP / length;
                self.line((x + dx * overlap, y + dy * overlap), end, color, WIRE_WIDTH);
            }
        }
    }

    fn rect(&mut self, Box2 { x, y, w, h }: Box2, stroke: &str, fill: &str, thickness: f32) {
        write!(self.0, r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" stroke="{stroke}" fill="{fill}" stroke-width="{thickness}"/>"#).unwrap();
    }

    fn circle(&mut self, (x, y): Point, radius: f32, color: &str, thickness: f32) {
        write!(self.0, r#"<circle cx="{x}" cy="{y}" r="{radius}" stroke="{color}" fill="none" stroke-width="{thickness}"/>"#).unwrap();
    }

    fn photo(&mut self, Box2 { x, y, w, h }: Box2, photo: &Photo) {
        write!(
            self.0,
            r#"<image x="{x}" y="{y}" width="{w}" height="{h}" xlink:href="{}"/>"#,
            photo.url
        )
        .unwrap();
    }

    fn rotated_photo(&mut self, frame: Box2, photo: &Photo, rotation: u16) -> Result<()> {
        if rotation == 0 {
            self.photo(frame, photo);
            return Ok(());
        }
        let (w, h) = if matches!(rotation, 90 | 270) {
            (frame.h, frame.w)
        } else {
            (frame.w, frame.h)
        };
        let (x, y) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
        write!(
            self.0,
            r#"<g transform="translate({x} {y}) rotate({rotation})">"#
        )?;
        self.photo(
            Box2 {
                x: -w / 2.0,
                y: -h / 2.0,
                w,
                h,
            },
            photo,
        );
        self.0.push_str("</g>");
        Ok(())
    }

    fn symbol(&mut self, frame: Box2, scale: f32, svg: &str, flipped: bool) -> Result<()> {
        let (x, horizontal_scale) = if flipped {
            (frame.right(), -scale)
        } else {
            (frame.x, scale)
        };
        write!(
            self.0,
            r#"<g transform="translate({x} {}) scale({horizontal_scale} {scale})" font-family="{FONT_NAME}">{svg}</g>"#,
            frame.y
        )?;
        Ok(())
    }
}

#[derive(Clone)]
struct Caption {
    text: String,
    second_line: String,
    parts: Vec<(String, u16)>,
    font: f32,
}

impl Caption {
    fn fields(fields: &[(&str, u16)], separator: &str, font: f32) -> Self {
        let fields: Vec<_> = fields.iter().filter(|(text, _)| !text.is_empty()).collect();
        if fields.iter().any(|(_, angle)| *angle != 0) {
            let mut parts: Vec<(String, u16)> = Vec::new();
            for &(text, angle) in fields {
                if let Some((previous, _)) = parts
                    .last_mut()
                    .filter(|(_, last)| angle != 0 && *last == angle)
                {
                    previous.push_str(separator);
                    previous.push_str(text);
                } else {
                    parts.push((text.to_owned(), angle));
                }
            }
            Self {
                text: String::new(),
                second_line: String::new(),
                parts,
                font,
            }
        } else {
            let text = fields
                .into_iter()
                .map(|&(text, _)| text)
                .collect::<Vec<_>>()
                .join(separator);
            Self {
                text,
                second_line: String::new(),
                parts: Vec::new(),
                font,
            }
        }
    }

    fn has_rotation(&self) -> bool {
        !self.parts.is_empty()
    }

    fn part_size(&self, text: &str, angle: u16) -> Point {
        let length = width(text, self.font) + 2.0;
        let height = self.font * (14.0 / COMPONENT_FONT);
        if matches!(angle, 90 | 270) {
            (height, length)
        } else {
            (length, height)
        }
    }

    fn width(&self) -> f32 {
        if self.has_rotation() {
            self.parts
                .iter()
                .map(|(text, angle)| self.part_size(text, *angle).0)
                .sum::<f32>()
                + 5.0 * (self.parts.len() - 1) as f32
        } else {
            width(&self.text, self.font).max(width(&self.second_line, self.font))
        }
    }

    fn height(&self) -> f32 {
        self.parts
            .iter()
            .map(|(text, angle)| self.part_size(text, *angle).1)
            .fold(10.0, f32::max)
    }

    fn height_beyond(&self, available: f32) -> f32 {
        if self.has_rotation() {
            (self.height() - available).max(0.0)
        } else {
            0.0
        }
    }

    fn draw(&self, page: &mut Canvas, (mut x, y): Point, color: &str) {
        let cy = y + self.height() / 2.0;
        for (text, angle) in &self.parts {
            let (w, _) = self.part_size(text, *angle);
            let cx = x + w / 2.0;
            let baseline = center_to_baseline(text, self.font);
            if *angle == 0 {
                page.text((cx, cy + baseline), text, self.font, color, Align::Middle);
            } else {
                write!(
                    page.0,
                    r#"<g transform="translate({cx} {cy}) rotate({angle})">"#
                )
                .unwrap();
                page.text((0.0, baseline), text, self.font, color, Align::Middle);
                page.0.push_str("</g>");
            }
            x += w + 5.0;
        }
    }
}

#[derive(Clone)]
struct InlinePart<'a> {
    template: &'a Template,
    near: &'a Anchor,
    far: &'a Anchor,
    caption: Caption,
    scale_override: Option<f32>,
}

impl InlinePart<'_> {
    fn scale(&self) -> f32 {
        self.scale_override.unwrap_or(COMPONENT_SCALE)
    }

    fn width(&self) -> f32 {
        (self.template.size.0 * self.scale()).max(self.caption.width() + 6.0)
    }

    fn extents(&self) -> Point {
        let above = self.near.y * self.scale();
        let below = self.template.size.1 * self.scale() - above + self.caption_depth();
        (above, below)
    }

    fn caption_depth(&self) -> f32 {
        COMPONENT_BASELINE + 3.0 + self.caption.height_beyond(7.0)
    }
}

struct Lead<'a> {
    anchor: &'a Anchor,
    name: &'a str,
    component: Option<InlinePart<'a>>,
    label_style: Option<&'a crate::project::LabelStyle>,
}

fn label_box(
    name: &str,
    font: f32,
    style: Option<&crate::project::LabelStyle>,
) -> Option<LabelBox> {
    let style = style?;
    if name.is_empty()
        || style
            .shape
            .is_none_or(|shape| shape == crate::project::LabelShape::Text)
    {
        return None;
    }
    styled_box((width(name, font), font * LABEL_LINE_HEIGHT), style)
}

fn label_height(text: &str, size: f32) -> f32 {
    let (descender, ascender) = text_vertical_metrics(text);
    size * ((f32::from(ascender) - f32::from(descender)) / f32::from(font().units_per_em()))
        .max(1.0)
}

fn styled_box(
    (text_width, text_height): Point,
    style: &crate::project::LabelStyle,
) -> Option<LabelBox> {
    use crate::project::LabelShape;

    let shape = style.shape.unwrap_or(LabelShape::Text);
    if shape == LabelShape::Text {
        return None;
    }
    let stroke_width = if style.stroke.as_deref() == Some("none") {
        0.0
    } else {
        style.stroke_width.unwrap_or(0.75)
    };
    let w = text_width + 2.0 * style.padding_x.unwrap_or(5.0);
    let h = text_height + 2.0 * style.padding_y.unwrap_or(2.0);
    let limit = w.min(h) / 2.0;
    let radius = match shape {
        LabelShape::RoundedRect => style.radius.unwrap_or(3.0).min(limit),
        LabelShape::Pill => limit,
        _ => 0.0,
    };
    Some(LabelBox {
        w,
        h,
        radius,
        stroke_width,
    })
}

struct LabelBox {
    w: f32,
    h: f32,
    radius: f32,
    stroke_width: f32,
}

impl LabelBox {
    fn size(&self, rotated: bool) -> Point {
        let (w, h) = if rotated {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        };
        (w + self.stroke_width, h + self.stroke_width)
    }
}

fn paint_label_box(
    page: &mut Canvas,
    (x, y): Point,
    rotated: bool,
    (style, color): (&crate::project::LabelStyle, &str),
    label: &LabelBox,
) {
    let (w, h) = label.size(rotated);
    let left = x - (w - label.stroke_width) / 2.0;
    let top = y - (h - label.stroke_width) / 2.0;
    let (w, h) = (w - label.stroke_width, h - label.stroke_width);
    let fill = style.fill.as_deref().unwrap_or("none");
    let stroke = style.stroke.as_deref().unwrap_or(color);
    let LabelBox {
        radius,
        stroke_width,
        ..
    } = label;
    write!(page.0, r#"<rect x="{left}" y="{top}" width="{w}" height="{h}" rx="{radius}" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_width}"/>"#).unwrap();
}

fn draw_label_box(
    page: &mut Canvas,
    end: Point,
    outward: Point,
    rotated: bool,
    (name, font): (&str, f32),
    (style, color): (&crate::project::LabelStyle, &str),
    label: LabelBox,
) {
    let (w, h) = label.size(rotated);
    let (x, y) = (end.0 + outward.0 * w / 2.0, end.1 + outward.1 * h / 2.0);
    paint_label_box(page, (x, y), rotated, (style, color), &label);
    let text_color = style.text_color.as_deref().unwrap_or(color);
    let baseline = 0.4 * font;
    if rotated {
        write!(page.0, r#"<g transform="translate({x} {y}) rotate(90)">"#).unwrap();
        page.text((0.0, baseline), name, font, text_color, Align::Middle);
        page.0.push_str("</g>");
    } else {
        page.text((x, y + baseline), name, font, text_color, Align::Middle);
    }
}

impl Lead<'_> {
    fn label_box(&self, font: f32) -> Option<LabelBox> {
        label_box(self.name, font, self.label_style)
    }

    fn label_width(&self, font: f32) -> f32 {
        self.label_box(font)
            .map_or_else(|| width(self.name, font), |label| label.size(false).0)
    }

    fn label_half_height(&self, font: f32) -> Option<f32> {
        self.label_box(font).map(|label| label.size(false).1 / 2.0)
    }
}

fn component_gap(first: &InlinePart<'_>, second: &InlinePart<'_>) -> f32 {
    first.extents().1 + second.extents().0 + 2.0
}

fn lead_gap(first: &Lead<'_>, second: &Lead<'_>, spacing: f32, font: f32) -> f32 {
    let current = if first.component.is_some() != second.component.is_some() {
        font
    } else {
        spacing
    };
    let (a, b) = (
        first.label_half_height(font),
        second.label_half_height(font),
    );
    if a.is_none() && b.is_none() {
        return current;
    }
    current.max(a.unwrap_or(font / 2.0) + b.unwrap_or(font / 2.0) + 2.0)
}

fn lead_row_limits(leads: &[Lead<'_>], high: f32, spacing: f32, font: f32) -> Vec<f32> {
    let mut limits = vec![high; leads.len()];
    let mut next_component: Option<(usize, &InlinePart<'_>)> = None;
    for (i, lead) in leads.iter().enumerate().rev() {
        limits[i] -= (lead.label_half_height(font).unwrap_or_default() - 10.0).max(0.0);
        if i + 1 < leads.len() {
            limits[i] = limits[i].min(limits[i + 1] - lead_gap(lead, &leads[i + 1], spacing, font));
        }
        if let Some(component) = &lead.component {
            limits[i] = limits[i].min(high - (component.extents().1 - 10.0).max(0.0));
            if let Some((next, part)) = next_component {
                limits[i] = limits[i].min(limits[next] - component_gap(component, part));
            }
            next_component = Some((i, component));
        }
    }
    limits
}

fn lead_rows(
    leads: &[Lead<'_>],
    preferred: impl Iterator<Item = f32>,
    low: f32,
    high: f32,
    spacing: f32,
    font: f32,
) -> Vec<f32> {
    let limits = lead_row_limits(leads, high, spacing, font);
    let mut rows = Vec::with_capacity(leads.len());
    let mut previous_component: Option<(usize, &InlinePart<'_>)> = None;
    for (i, (lead, position)) in leads.iter().zip(preferred).enumerate() {
        let mut floor = rows
            .last()
            .map_or(low, |row| {
                row + lead_gap(&leads[i - 1], lead, spacing, font)
            })
            .max(low + (lead.label_half_height(font).unwrap_or_default() - 6.0).max(0.0));
        if let Some(component) = &lead.component {
            if let Some((previous, part)) = previous_component {
                floor = floor.max(rows[previous] + component_gap(part, component));
            }
            previous_component = Some((i, component));
        }
        rows.push(floor.max(position).min(limits[i]));
    }
    rows
}

fn vertical_rail(
    leads: &[Lead<'_>],
    side: Side,
    spacing: f32,
    padding: f32,
    font: f32,
) -> (f32, f32, f32) {
    let extents = leads.iter().flat_map(|lead| {
        [
            lead.component.as_ref().map(InlinePart::extents),
            lead.label_half_height(font).map(|half| (half, half)),
        ]
        .into_iter()
        .flatten()
    });
    let Some((above, below)) = extents.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))) else {
        return (10.0, spacing, padding + leads.len() as f32 * spacing);
    };
    let step = spacing.max(above + below + 3.0);
    let (inner, outer) = if side == Side::Top {
        (below, above)
    } else {
        (above, below)
    };
    let start = (inner + 3.0).max(10.0);
    (
        start,
        step,
        start + (leads.len() - 1) as f32 * step + outer + 3.0,
    )
}

fn captions<'a>(device: &'a Device, template: &'a Template) -> Result<(&'a str, Cow<'a, str>)> {
    let name = if device.name.is_empty() {
        string(&template.public, "name")?
    } else {
        &device.name
    };
    let note = if device.note.is_empty() {
        Cow::Borrowed(string(&template.public, "model")?)
    } else if template.public["note_append"] == true {
        let model = string(&template.public, "model")?;
        if model.is_empty() {
            Cow::Borrowed(device.note.as_str())
        } else {
            Cow::Owned(format!("{model} · {}", device.note))
        }
    } else {
        Cow::Borrowed(device.note.as_str())
    };
    Ok((name, note))
}

fn component_caption(
    device: &Device,
    template: &Template,
    artwork_angle: u16,
    stacked: bool,
) -> Result<Caption> {
    let (name, note) = captions(device, template)?;
    let [reference_angle, name_angle, note_angle] = device.text_angles(artwork_angle);
    let station = device
        .station
        .as_ref()
        .map(|station| format!("站号 {station}"))
        .unwrap_or_default();
    if stacked && [reference_angle, name_angle, note_angle] == [0; 3] {
        let mut caption =
            Caption::fields(&[(&device.reference, 0), (name, 0)], " ", COMPONENT_FONT);
        caption.second_line =
            Caption::fields(&[(&note, 0), (&station, 0)], " ", COMPONENT_FONT).text;
        return Ok(caption);
    }
    Ok(Caption::fields(
        &[
            (&device.reference, reference_angle),
            (name, name_angle),
            (&note, note_angle),
            (&station, 0),
        ],
        " ",
        COMPONENT_FONT,
    ))
}

struct Block<'a> {
    device: &'a Device,
    template: &'a Template,
    heading: Caption,
    note: Caption,
    groups: [Vec<Lead<'a>>; 4],
    insets: (f32, f32, f32, f32),
    font_size: f32,
    spacing: f32,
    compact_caption: bool,
    rails: [(f32, f32, f32); 2],
    component_columns: [Point; 4],
    group_sides: [Option<GroupSide<'a>>; 4],
    title_style: &'a crate::project::LabelStyle,
    title_box: Option<LabelBox>,
    photo_style: Option<&'a crate::project::ModuleStyle>,
}

fn minimum_scale(template: &Template) -> Result<f32> {
    if matches!(template.asset, Asset::Photograph(_)) {
        Ok(0.55)
    } else {
        Ok(template.public["min_scale"]
            .as_f64()
            .context("模板缺少 min_scale")? as f32)
    }
}

impl<'a> Block<'a> {
    fn new(device: &'a Device, template: &'a Template, plan: &'a Plan) -> Result<Self> {
        if let Some(scale) = device.module_scale {
            let (w, h) = template.size;
            ensure!(
                w.min(h) * scale >= PAGE.0 * f32::EPSILON,
                "{} 的 module_scale 太小，模块尺寸低于图纸坐标精度",
                device.reference
            );
        }
        let (name, model) = captions(device, template)?;
        let [reference_angle, name_angle, note_angle] = device.text_angles(0);
        let compact_caption = template.component_anchors().is_some();
        let heading = Caption::fields(
            &[(&device.reference, reference_angle), (name, name_angle)],
            "   ",
            14.0,
        );
        let title_style = &device.module_style.title;
        let title_box = styled_box(
            (
                heading.width(),
                if heading.has_rotation() {
                    heading.height()
                } else {
                    label_height(&heading.text, heading.font)
                },
            ),
            title_style,
        );
        let photo_style = (matches!(template.asset, Asset::Photograph(_))
            && device.module_style.has_body())
        .then_some(&device.module_style);
        let note = if compact_caption {
            component_caption(device, template, 0, false)?
        } else if note_angle != 0 && !model.is_empty() {
            let station = device
                .station
                .as_ref()
                .map(|station| format!("站号 {station}"))
                .unwrap_or_default();
            Caption::fields(
                &[(&model, note_angle), (&station, 0)],
                " · ",
                COMPONENT_FONT,
            )
        } else {
            let mut note = model.into_owned();
            if let Some(station) = &device.station {
                write!(note, " · 站号 {station}")?;
            }
            Caption::fields(&[(&note, 0)], "", COMPONENT_FONT)
        };
        let mut configured: [Vec<_>; 4] = Default::default();
        for group in plan.lead_groups.get(&device.id).into_iter().flatten() {
            let side = template
                .anchors
                .iter()
                .find(|anchor| anchor.pin == group.runs[0].pin)
                .context("缺少引线组端子")?
                .side;
            configured[SIDES.iter().position(|&value| value == side).unwrap()].push(group);
        }
        let mut groups: [Vec<Lead<'_>>; 4] = Default::default();
        for anchor in &template.anchors {
            let key = format!("{}.{}", device.id, anchor.pin);
            let Some(name) = plan.members.get(&key) else {
                continue;
            };
            let side = SIDES.iter().position(|&side| side == anchor.side).unwrap();
            let (name, component) = if let Some(link) = plan.inline.get(&key) {
                let direction = (template.adjustable_pins || !configured[side].is_empty())
                    .then(|| lead_orientation(anchor.side));
                let part = inline_part(plan, link, direction, false)?;
                let (device, _) = &plan.devices[link.device];
                let net = plan.members.get(&format!("{}.{}", device.id, part.far.pin));
                (net.map(String::as_str).unwrap_or(""), Some(part))
            } else {
                (name.as_str(), None)
            };
            groups[side].push(Lead {
                anchor,
                name,
                component,
                label_style: plan.net_label_styles.get(name),
            });
        }
        for (side, group) in SIDES.into_iter().zip(&mut groups) {
            group.sort_by(|a, b| match side {
                Side::Top | Side::Bottom => a.anchor.x.total_cmp(&b.anchor.x),
                Side::Left | Side::Right => a.anchor.y.total_cmp(&b.anchor.y),
            });
        }
        let compact = template.public["parameters"]
            .as_object()
            .is_some_and(|p| !p.is_empty())
            || groups.iter().any(|group| group.len() >= 16);
        let (font_size, spacing) = if compact { (8.0, 9.0) } else { (10.0, 15.0) };
        let padding = if matches!(template.asset, Asset::Photograph(_)) {
            12.0
        } else {
            6.0
        };
        let mut reserve = [padding; 4];
        let mut component_columns = [(0.0, 0.0); 4];
        let mut group_sides = [None, None, None, None];
        for (i, group) in groups.iter().enumerate() {
            let side = SIDES[i];
            let on_side = &configured[i];
            if !on_side.is_empty() || (template.adjustable_pins && !group.is_empty()) {
                group_sides[i] = Some(GroupSide::new(
                    side, group, on_side, plan, font_size, spacing,
                )?);
                continue;
            }
            if !compact_caption
                && !group.is_empty()
                && group.iter().all(|lead| lead.component.is_none())
            {
                let minimum = device.module_scale.unwrap_or(minimum_scale(template)?);
                let straight = GroupSide::new(side, group, on_side, plan, font_size, spacing)?;
                if straight
                    .minimum_scale()
                    .is_ok_and(|required| required <= minimum)
                {
                    group_sides[i] = Some(straight);
                    continue;
                }
            }
            let ordinary = group
                .iter()
                .filter(|lead| lead.component.is_none())
                .map(|lead| lead.label_width(font_size))
                .reduce(f32::max);
            if let Some(ordinary) = ordinary {
                reserve[i] = ordinary + 32.0;
            }
            let attached = group.iter().filter_map(|lead| {
                lead.component
                    .as_ref()
                    .map(|part| (part.width(), lead.label_width(font_size)))
            });
            if let Some((span, far_labels)) = attached.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))) {
                // Keep the small print in its own column so unrelated leads can stay straight.
                let start = ordinary.map_or(0.0, |ordinary| ordinary + 12.0);
                component_columns[i] = (start, span);
                reserve[i] = reserve[i].max(32.0 + start + span + far_labels);
            }
        }
        let rails = [
            if group_sides[2].is_none() {
                vertical_rail(&groups[2], Side::Top, spacing, padding, font_size)
            } else {
                (0.0, 0.0, 0.0)
            },
            if group_sides[3].is_none() {
                vertical_rail(&groups[3], Side::Bottom, spacing, padding, font_size)
            } else {
                (0.0, 0.0, 0.0)
            },
        ];
        let photo_pad = if photo_style.is_some() { 6.0 } else { 0.0 };
        let insets = (
            reserve[0],
            (if compact_caption {
                0.0
            } else {
                38.0 + title_box.as_ref().map_or_else(
                    || heading.height_beyond(19.0),
                    |label| (label.size(false).1 - 19.0).max(0.0),
                ) + note.height_beyond(7.0)
            }) + rails[0].2
                + photo_pad,
            reserve[1].max(reserve[2]).max(reserve[3]),
            rails[1].2
                + photo_pad
                + if compact_caption {
                    10.0 + note.height_beyond(7.0)
                } else {
                    0.0
                },
        );
        Ok(Self {
            device,
            template,
            heading,
            note,
            groups,
            insets,
            font_size,
            spacing,
            compact_caption,
            rails,
            component_columns,
            group_sides,
            title_style,
            title_box,
            photo_style,
        })
    }

    fn margins(&self, scale: f32) -> ((f32, f32, f32, f32), Point) {
        let (mut left, mut top, mut right, mut bottom) = self.insets;
        let (mut above, mut below) = (0.0_f32, 0.0_f32);
        for (side, group) in SIDES.into_iter().zip(&self.group_sides) {
            let Some(group) = group else { continue };
            if matches!(side, Side::Left | Side::Right) {
                let (a, b) = group.overflow(scale, self.template.size.1);
                (above, below) = (above.max(a), below.max(b));
                if side == Side::Left {
                    left = left.max(group.depth);
                } else {
                    right = right.max(group.depth);
                }
            } else {
                let (a, b) = group.overflow(scale, self.template.size.0);
                (left, right) = (left.max(a), right.max(b));
                if side == Side::Top {
                    top += group.depth;
                } else {
                    bottom += group.depth;
                }
            }
        }
        ((left, top + above, right, bottom + below), (above, below))
    }

    fn horizontal_space(&self, scale: f32) -> (f32, f32) {
        let ((left, _, right, _), _) = self.margins(scale);
        let half_symbol = self.template.size.0 * scale / 2.0;
        let half_caption = if self.compact_caption {
            self.note.width() / 2.0 + 6.0
        } else {
            let heading_width = self
                .title_box
                .as_ref()
                .map_or_else(|| self.heading.width(), |label| label.size(false).0);
            heading_width.max(self.note.width()) / 2.0 + 10.0
        };
        (
            (half_symbol + left).max(half_caption),
            (half_symbol + right).max(half_caption),
        )
    }

    fn size(&self, scale: f32) -> (f32, f32) {
        let (left, right) = self.horizontal_space(scale);
        let ((_, top, _, bottom), _) = self.margins(scale);
        let base: f32 = if self.compact_caption {
            18.0
        } else {
            60.0 + self.header_extra()
        };
        let mut min_height = base;
        for (group, layout) in self.groups[..2].iter().zip(&self.group_sides) {
            if !group.is_empty() && layout.is_none() {
                let limits = lead_row_limits(group, 0.0, self.spacing, self.font_size);
                let top_extra = (group[0]
                    .label_half_height(self.font_size)
                    .unwrap_or_default()
                    - 6.0)
                    .max(0.0);
                min_height = min_height.max(base + top_extra - limits[0]);
            }
        }
        (
            left + right,
            min_height.max(self.template.size.1 * scale + top + bottom),
        )
    }

    fn heading_extra(&self) -> f32 {
        self.title_box.as_ref().map_or_else(
            || self.heading.height_beyond(19.0),
            |label| (label.size(false).1 - 19.0).max(0.0),
        )
    }

    fn header_extra(&self) -> f32 {
        self.heading_extra() + self.note.height_beyond(7.0)
    }

    fn scale(&self, factor: f32) -> Result<f32> {
        if let Some(scale) = self.device.module_scale {
            return Ok(scale);
        }
        let min = minimum_scale(self.template)?;
        let scale = if matches!(self.template.asset, Asset::Photograph(_)) {
            (0.75 * factor).max(min)
        } else {
            let nominal = if self.template.adjustable_pins
                && self.group_sides[..2].iter().any(Option::is_some)
            {
                0.90
            } else {
                0.95
            };
            (nominal * factor).max(min)
        };
        Ok(scale.max(self.minimum_lead_scale()?))
    }

    fn minimum_lead_scale(&self) -> Result<f32> {
        self.group_sides
            .iter()
            .flatten()
            .try_fold(
                0.0_f32,
                |scale, group| Ok(scale.max(group.minimum_scale()?)),
            )
    }
}

fn drawing_template(device: &Device, template: &Template, plan: &Plan) -> Result<Option<Template>> {
    let rotated = (device.rotation != 0).then(|| {
        let mut rotated = template.clone();
        rotated.rotate(device.rotation);
        rotated
    });
    let reflowed = reflow_template(device, rotated.as_ref().unwrap_or(template), plan)?;
    Ok(reflowed.or(rotated))
}

fn reflow_template(device: &Device, template: &Template, plan: &Plan) -> Result<Option<Template>> {
    if !template.adjustable_pins {
        return Ok(None);
    }
    let block = Block::new(device, template, plan)?;
    let minimum = device.module_scale.unwrap_or(minimum_scale(template)?);
    if block.minimum_lead_scale()? <= minimum {
        return Ok(None);
    }
    let clearances: Vec<_> = block
        .group_sides
        .iter()
        .flatten()
        .flat_map(|group| group.clearances(minimum))
        .map(|(before, after, gap)| {
            if matches!(device.rotation, 90 | 180) {
                (after, before, gap)
            } else {
                (before, after, gap)
            }
        })
        .collect();
    let mut adjusted = crate::library::load_with_layout(
        &device.template,
        device.view.as_deref(),
        device.parameters.as_ref(),
        &plan.internal,
        device.layout.as_ref(),
        &clearances,
    )?;
    adjusted.apply_module_style(&device.module_style)?;
    adjusted.rotate(device.rotation);
    for anchor in &template.anchors {
        if plan
            .members
            .contains_key(&format!("{}.{}", device.id, anchor.pin))
        {
            ensure!(
                adjusted.anchors.iter().any(|after| after.pin == anchor.pin),
                "重排后的符号缺少已接线管脚 {}",
                anchor.pin
            );
        }
    }
    Ok(Some(adjusted))
}

fn place_rows(preferred: Vec<f32>, low: f32, high: f32, spacing: f32) -> Result<Vec<f32>> {
    let count = preferred.len();
    ensure!(
        count <= 1 || high - low >= (count - 1) as f32 * spacing,
        "网络标签空间不足，请分图页"
    );
    let mut rows = Vec::with_capacity(count);
    for (index, position) in preferred.into_iter().enumerate() {
        let floor = rows.last().map(|last| last + spacing).unwrap_or(low);
        let ceiling = high - (count - index - 1) as f32 * spacing;
        rows.push(floor.max(position).min(ceiling));
    }
    Ok(rows)
}

fn pack(sizes: &[(f32, f32)], (available_width, available_height): Point) -> Option<Vec<Point>> {
    let (mut x, mut y, mut row_height) = (0.0, 0.0, 0.0_f32);
    let mut positions = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        if x != 0.0 && x + w > available_width {
            (x, y, row_height) = (0.0, y + row_height + 12.0, 0.0);
        }
        if w > available_width || y + h > available_height {
            return None;
        }
        positions.push((x, y));
        x += w + 12.0;
        row_height = row_height.max(h);
    }
    Some(positions)
}

fn align_columns(positions: &mut [Point], blocks: &[Block<'_>], scales: &[f32], page_width: f32) {
    let mut aligned = positions.to_vec();
    let (mut index, mut x) = (0, 0.0);
    while index < positions.len() {
        let end = index + positions[index..].partition_point(|point| point.0 == positions[index].0);
        let spaces: Vec<_> = blocks[index..end]
            .iter()
            .zip(&scales[index..end])
            .map(|(block, scale)| block.horizontal_space(*scale))
            .collect();
        let (left, right) = spaces
            .iter()
            .copied()
            .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
            .unwrap();
        for (point, (inset, _)) in aligned[index..end].iter_mut().zip(spaces) {
            point.0 = x + left - inset;
        }
        x += left + right + 12.0;
        index = end;
    }
    if x - 12.0 <= page_width {
        positions.copy_from_slice(&aligned);
    }
}

fn align_shelf_columns(
    positions: &mut [Point],
    blocks: &[Block<'_>],
    scales: &[f32],
    page_width: f32,
) {
    if positions[0].1 == positions[positions.len() - 1].1 {
        return;
    }
    let mut columns: Vec<Point> = Vec::new();
    let mut entries = Vec::new();
    let (mut previous_y, mut column) = (None, 0);
    for ((&(_, y), block), &scale) in positions.iter().zip(blocks).zip(scales) {
        column = if previous_y == Some(y) { column + 1 } else { 0 };
        previous_y = Some(y);
        let (left, right) = block.horizontal_space(scale);
        if let Some(bounds) = columns.get_mut(column) {
            *bounds = (bounds.0.max(left), bounds.1.max(right));
        } else {
            columns.push((left, right));
        }
        entries.push((column, left));
    }
    let mut x = 0.0;
    let centers: Vec<_> = columns
        .into_iter()
        .map(|(left, right)| {
            let center = x + left;
            x += left + right + 12.0;
            center
        })
        .collect();
    if x - 12.0 <= page_width {
        for (position, (column, left)) in positions.iter_mut().zip(entries) {
            position.0 = centers[column] - left;
        }
    }
}

fn layout(
    blocks: &[Block<'_>],
    (page_width, page_height): Point,
    sheet: &str,
) -> Result<Vec<(Point, f32)>> {
    for block in blocks {
        if let Some(scale) = block.device.module_scale {
            let minimum = minimum_scale(block.template)?;
            if scale < minimum {
                eprintln!(
                    "接线图警告：图页 {sheet} 的 {} 使用 module_scale={scale}，低于自动缩放下限 {minimum}，请核对端子和文字可读性",
                    block.device.reference
                );
            }
            ensure!(
                block.minimum_lead_scale()? <= scale,
                "图页 {sheet} 的 {} 按 module_scale={scale} 绘制时引线净空不足",
                block.device.reference
            );
        }
    }
    for factor in [1.0, 0.9, 0.8, 0.7, 0.0] {
        let scales = blocks
            .iter()
            .map(|block| block.scale(factor))
            .collect::<Result<Vec<_>>>()?;
        let sizes: Vec<_> = blocks
            .iter()
            .zip(&scales)
            .map(|(block, scale)| block.size(*scale))
            .collect();
        let positions = if let Some(mut positions) = pack(&sizes, (page_width, page_height)) {
            align_shelf_columns(&mut positions, blocks, &scales, page_width);
            positions
        } else {
            let columns: Vec<_> = sizes.iter().map(|&(w, h)| (h, w)).collect();
            let Some(columns) = pack(&columns, (page_height, page_width)) else {
                continue;
            };
            let mut positions: Vec<_> = columns.into_iter().map(|(y, x)| (x, y)).collect();
            align_columns(&mut positions, blocks, &scales, page_width);
            positions
        };
        let used = positions
            .iter()
            .zip(&sizes)
            .map(|(point, size)| point.0 + size.0)
            .reduce(f32::max)
            .unwrap_or(0.0);
        let offset = (page_width - used) / 2.0;
        return Ok(positions
            .into_iter()
            .map(|(x, y)| (x + offset, y))
            .zip(scales)
            .collect());
    }
    let remedy = if blocks
        .iter()
        .any(|block| block.device.module_scale.is_some())
    {
        "请调整 module_scale 或将部分模块移至其他图页"
    } else {
        "请将部分模块移至其他图页"
    };
    bail!("图页 {sheet} 的模块及网络标签空间不足，{remedy}")
}

fn draw_inline(
    page: &mut Canvas,
    start: Point,
    elbow: Point,
    (rail, row): Point,
    lead: &Lead<'_>,
    (direction, (clearance, span)): (f32, Point),
    color: &str,
) -> Result<f32> {
    let component = lead.component.as_ref().context("缺少组合元件")?;
    let artwork = component.template.mounted_symbol(|_| true)?;
    let center = rail + direction * (clearance + span / 2.0);
    let flipped = (component.far.x - component.near.x) * direction < 0.0;
    let (w, h) = component.template.size;
    let middle = (component.near.x + component.far.x) / 2.0;
    let scale = component.scale();
    let frame = Box2 {
        x: center - (if flipped { w - middle } else { middle }) * scale,
        y: row - component.near.y * scale,
        w: w * scale,
        h: h * scale,
    };
    let half = (component.far.x - component.near.x).abs() * scale / 2.0;
    page.wire(start, elbow, (rail, row), color);
    page.line(
        (rail, row),
        (center - direction * half, row),
        color,
        WIRE_WIDTH,
    );
    page.symbol(frame, scale, &artwork.svg, flipped)?;
    page.terminal_wires(
        &artwork.terminal_leads,
        |(x, y)| {
            (
                frame.x + (if flipped { w - x } else { x }) * scale,
                frame.y + y * scale,
            )
        },
        color,
    );
    let caption = &component.caption;
    if caption.has_rotation() {
        caption.draw(
            page,
            (center - caption.width() / 2.0, frame.bottom() + 3.0),
            MUTED,
        );
    } else {
        page.text(
            (center, frame.bottom() + COMPONENT_BASELINE),
            &caption.text,
            COMPONENT_FONT,
            MUTED,
            Align::Middle,
        );
    }
    let rail = rail + direction * (clearance + span);
    if !lead.name.is_empty() {
        page.line(
            (center + direction * half, row),
            (rail, row),
            color,
            WIRE_WIDTH,
        );
    }
    Ok(rail)
}

fn draw_device(
    page: &mut Canvas,
    (x, y): Point,
    block: &Block<'_>,
    scale: f32,
    plan: &Plan,
) -> Result<()> {
    let (dw, dh) = block.size(scale);
    let center = x + block.horizontal_space(scale).0;
    let caption = &block.note;
    let caption_x = center - caption.width() / 2.0;
    let (w, h) = block.template.size;
    let ((_, top, _, _), (above, below)) = block.margins(scale);
    if !block.compact_caption {
        let heading = &block.heading;
        let title_color = block.title_style.text_color.as_deref().unwrap_or(INK);
        if let Some(label) = &block.title_box {
            let cy = y + 3.0 + label.size(false).1 / 2.0;
            paint_label_box(page, (center, cy), false, (block.title_style, INK), label);
            if heading.has_rotation() {
                heading.draw(
                    page,
                    (center - heading.width() / 2.0, cy - heading.height() / 2.0),
                    title_color,
                );
            } else {
                page.text(
                    (center, cy + center_to_baseline(&heading.text, heading.font)),
                    &heading.text,
                    heading.font,
                    title_color,
                    Align::Middle,
                );
            }
        } else if heading.has_rotation() {
            heading.draw(page, (center - heading.width() / 2.0, y + 3.0), title_color);
        } else {
            page.text(
                (center, y + 19.0),
                &heading.text,
                heading.font,
                title_color,
                Align::Middle,
            );
        }
        let title_extra = block.heading_extra();
        if caption.has_rotation() {
            caption.draw(page, (caption_x, y + 25.0 + title_extra), MUTED);
        } else {
            page.text(
                (center, y + 32.0 + title_extra),
                &caption.text,
                COMPONENT_FONT,
                MUTED,
                Align::Middle,
            );
        }
        let separator = y + 38.0 + block.header_extra();
        page.line((x + 10.0, separator), (x + dw - 10.0, separator), RULE, 0.5);
    }
    let frame = Box2 {
        x: center - w * scale / 2.0,
        y: y + top,
        w: w * scale,
        h: h * scale,
    };
    match &block.template.asset {
        Asset::Symbol(svg) => {
            if block.template.has_component_terminals()
                && block.groups.iter().any(|group| !group.is_empty())
            {
                let artwork = block.template.mounted_symbol(|pin| {
                    block
                        .groups
                        .iter()
                        .flatten()
                        .any(|lead| lead.anchor.pin == pin)
                })?;
                page.symbol(frame, scale, &artwork.svg, false)?;
                page.terminal_wires(
                    &artwork.terminal_leads,
                    |(x, y)| (frame.x + x * scale, frame.y + y * scale),
                    &plan.external,
                );
            } else {
                page.symbol(frame, scale, svg, false)?;
            }
        }
        Asset::Photograph(photo) => {
            if let Some(style) = block.photo_style {
                use crate::project::ModuleShape;
                let radius = match style.shape {
                    Some(ModuleShape::Rect) => 0.0,
                    Some(ModuleShape::RoundedRect) => style.body.radius.unwrap_or(5.0).min(4.0),
                    _ => style.body.radius.unwrap_or_default().min(4.0),
                };
                let (x, y, w, h) = (frame.x - 4.0, frame.y - 4.0, frame.w + 8.0, frame.h + 8.0);
                let fill = style.body.fill.as_deref().unwrap_or("none");
                let stroke = style.body.stroke.as_deref().unwrap_or(RULE);
                let width = style.body.stroke_width.unwrap_or(1.0).min(4.0);
                write!(
                    page.0,
                    r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" fill="{fill}" stroke="{stroke}" stroke-width="{width}"/>"#
                )?;
            }
            page.rotated_photo(frame, photo, block.template.rotation)?;
        }
    }
    if block.compact_caption {
        if caption.has_rotation() {
            caption.draw(page, (caption_x, frame.bottom() + below + 3.0), MUTED);
        } else {
            page.text(
                (center, frame.bottom() + 6.0),
                &caption.text,
                COMPONENT_FONT,
                MUTED,
                Align::Middle,
            );
        }
    }
    let mut marks = Vec::new();
    for (side_index, (side, entries)) in SIDES.into_iter().zip(&block.groups).enumerate() {
        if entries.is_empty() {
            continue;
        }
        if let Some(group) = &block.group_sides[side_index] {
            let offset = match side {
                Side::Top => above,
                Side::Bottom => below,
                _ => 0.0,
            };
            group.draw(page, frame, scale, offset, block.font_size, &plan.external)?;
            marks.extend(entries.iter().map(|lead| {
                let anchor = lead.anchor;
                (
                    anchor.pin.as_str(),
                    (frame.x + anchor.x * scale, frame.y + anchor.y * scale),
                )
            }));
            continue;
        }
        let vertical = matches!(side, Side::Top | Side::Bottom);
        let rows = if vertical {
            Vec::new()
        } else {
            lead_rows(
                entries,
                entries.iter().map(|lead| frame.y + lead.anchor.y * scale),
                y + if block.compact_caption {
                    6.0
                } else {
                    50.0 + block.header_extra()
                },
                y + dh - 10.0,
                block.spacing,
                block.font_size,
            )
        };
        let count = entries.len();
        for (index, lead) in entries.iter().enumerate() {
            let anchor = lead.anchor;
            let start = (frame.x + anchor.x * scale, frame.y + anchor.y * scale);
            let left = side == Side::Left;
            let (row, elbow) = if vertical {
                let (first, step, _) = block.rails[usize::from(side == Side::Bottom)];
                let offset = first + (count - index - 1) as f32 * step;
                let row = if side == Side::Top {
                    frame.y - offset - above
                } else {
                    frame.bottom() + offset + below
                };
                (row, (start.0, row))
            } else {
                (
                    rows[index],
                    (start.0 + if left { -6.0 } else { 6.0 }, start.1),
                )
            };
            let mut rail = if left {
                frame.x - 20.0
            } else {
                frame.right() + 20.0
            };
            let (direction, align) = if left {
                (-1.0, Align::End)
            } else {
                (1.0, Align::Start)
            };
            if lead.component.is_some() {
                rail = draw_inline(
                    page,
                    start,
                    elbow,
                    (rail, row),
                    lead,
                    (direction, block.component_columns[side_index]),
                    &plan.external,
                )?;
            } else {
                page.wire(start, elbow, (rail, row), &plan.external);
            }
            let text_color = lead
                .label_style
                .and_then(|style| style.text_color.as_deref())
                .unwrap_or(&plan.external);
            if let (Some(style), Some(label)) = (lead.label_style, lead.label_box(block.font_size))
            {
                draw_label_box(
                    page,
                    (rail, row),
                    (direction, 0.0),
                    false,
                    (lead.name, block.font_size),
                    (style, &plan.external),
                    label,
                );
            } else if !lead.name.is_empty() {
                page.text(
                    (
                        rail + direction * 5.0,
                        row + center_to_baseline(lead.name, block.font_size),
                    ),
                    lead.name,
                    block.font_size,
                    text_color,
                    align,
                );
            }
            marks.push((anchor.pin.as_str(), start));
        }
    }
    if matches!(block.template.asset, Asset::Photograph(_)) {
        draw_marks(page, frame, &marks, &plan.internal, true)?;
    }
    Ok(())
}

fn draw_marks(
    page: &mut Canvas,
    frame: Box2,
    marks: &[(&str, Point)],
    color: &str,
    compact: bool,
) -> Result<()> {
    let (size, height, mut radius, inset, padding, half) = if compact {
        (8.0, 12.0, 3.0_f32, 16.0, 4.0, 6.0)
    } else {
        (10.0, 17.0, 5.0, 31.0, 6.0, 8.0)
    };
    let stroke = if compact { 1.15 } else { 1.6 };
    // Account for stroke thickness and keep a half-point gap between marker rings.
    for (index, &(first, (x, y))) in marks.iter().enumerate() {
        for &(second, (u, v)) in &marks[..index] {
            radius = radius.min(((x - u).hypot(y - v) - stroke - 0.5) / 2.0);
            ensure!(
                radius >= 1.5,
                "照片接点 {first}、{second} 太近，请放大照片或核对锚点"
            );
        }
    }
    let mut boxes = Vec::new();
    for direction in [1.0, -1.0] {
        let mut entries: Vec<_> = marks
            .iter()
            .filter_map(|&(name, (x, y))| {
                let w = width(name, size) + 2.0 * padding;
                let right = x + inset + w <= frame.right();
                (right == (direction > 0.0)).then_some((name, x, y, w))
            })
            .collect();
        entries.sort_by(|a, b| a.2.total_cmp(&b.2));
        let low = frame.y + 1.0;
        let high = frame.bottom() - height - 1.0;
        let preferred: Vec<_> = entries.iter().map(|entry| entry.2 - half).collect();
        let rows = if compact {
            place_rows(preferred, low, high, height + 1.0)?
        } else {
            preferred
                .into_iter()
                .map(|y| y.min(high).max(low))
                .collect()
        };
        for ((name, x, y, w), ty) in entries.into_iter().zip(rows) {
            let tx = if direction > 0.0 {
                x + inset
            } else {
                x - inset - w
            };
            let tag = Box2 {
                x: tx,
                y: ty,
                w,
                h: height,
            };
            ensure!(
                frame.contains(tag) && !boxes.iter().any(|&other| tag.intersects(other)),
                "照片标签空间不足 {name}"
            );
            boxes.push(tag);
            page.circle((x, y), radius, color, stroke);
            page.line(
                (x + radius * direction, y),
                (if direction > 0.0 { tx } else { tx + w }, ty + half),
                color,
                if compact { 0.75 } else { 1.0 },
            );
            page.rect(tag, color, "#ffffff", 0.65);
            page.text(
                (tx + padding, ty + half + center_to_baseline(name, size)),
                name,
                size,
                color,
                Align::Start,
            );
        }
    }
    Ok(())
}

fn draw_sheet_photo(page: &mut Canvas, photo: &SheetPhoto, plan: &Plan) -> Result<()> {
    let frame = Box2 {
        x: 410.0,
        y: 108.0,
        w: 400.0,
        h: 306.0,
    };
    page.rect(frame, RULE, "#f7fafc", 0.65);
    page.text(
        (frame.x + 10.0, frame.y + 23.0),
        "实物接口",
        16.0,
        INK,
        Align::Start,
    );
    let image = plan.photo(&photo.file)?;
    let scale = ((frame.w - 20.0) / image.width).min((frame.h - 85.0) / image.height);
    let target = Box2 {
        x: frame.x + 10.0,
        y: frame.y + 50.0,
        w: image.width * scale,
        h: image.height * scale,
    };
    page.photo(target, &image);
    ensure!(width(&photo.caption, 9.0) < frame.w - 20.0, "照片说明过长");
    page.text(
        (target.x, target.bottom() + 18.0),
        &photo.caption,
        9.0,
        MUTED,
        Align::Start,
    );
    let marks = photo
        .marks
        .iter()
        .map(|mark| {
            let endpoint = string(mark, "endpoint")?;
            let name = plan
                .endpoint_names
                .get(endpoint)
                .with_context(|| format!("照片端子引用无效 {endpoint}"))?;
            let (x, y) = photo_point(mark)?;
            Ok((
                name.as_str(),
                (target.x + x * target.w, target.y + y * target.h),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    draw_marks(page, target, &marks, &plan.internal, false)
}

pub struct Page {
    title: String,
    project_title: String,
    source: String,
    description: String,
    svg: String,
}

pub fn compose(plan: &Plan) -> Result<Vec<Page>> {
    ensure!(
        width(&plan.title, 11.0) < 610.0 && width(&plan.source, 9.0) < 778.0,
        "工程标题或来源说明过长"
    );
    let count = plan.sheets.len();
    plan.sheets.iter().enumerate().map(|(number, sheet)| {
        ensure!(width(&sheet.title, 27.0) < 610.0, "图页 {} 的标题过长", sheet.id);
        let mut page = Canvas::default();
        page.rect(Box2 { x: 0.0, y: 0.0, w: PAGE.0, h: PAGE.1 }, "none", "#ffffff", 0.0);
        page.rect(Box2 { x: 32.0, y: 32.0, w: 4.0, h: 46.0 }, "none", ACCENT, 0.0);
        page.text((48.0, 41.0), &plan.title, 11.0, MUTED, Align::Start);
        page.text((48.0, 72.0), &sheet.title, 27.0, INK, Align::Start);
        page.text((808.0, 58.0), &format!("{} / {count:02}", sheet.id), 13.0, ACCENT, Align::End);
        page.line((32.0, 91.0), (810.0, 91.0), RULE, 0.65);
        page.text((32.0, 570.0), &plan.source, 9.0, MUTED, Align::Start);
        page.line((32.0, 550.0), (810.0, 550.0), RULE, 0.65);
        let mut devices = Vec::new();
        for (index, (device, template)) in plan.devices.iter().enumerate() {
            if device.inline_at.is_some() || plan.grouped_devices.contains(&index) { continue; }
            if device.segments.is_empty() {
                if device.sheet == sheet.id { devices.push((device.clone(), template.clone())); }
            } else if let Some(segment) = device.segments.iter().find(|segment| segment.sheet == sheet.id) {
                let mut part = device.clone();
                let params = part.parameters.get_or_insert_with(|| serde_json::json!({})).as_object_mut().context("模块参数应为对象")?;
                params.insert("channel_start".into(), serde_json::json!(segment.start));
                params.insert("channel_end".into(), serde_json::json!(segment.end));
                let show_interfaces = segment.sheet == device.segments[0].sheet
                    && params.get("show_interfaces").and_then(serde_json::Value::as_bool).unwrap_or(true);
                params.insert("show_interfaces".into(), serde_json::json!(show_interfaces));
                let mut symbol = crate::library::load_with_layout(&part.template, part.view.as_deref(), part.parameters.as_ref(), &plan.internal, part.layout.as_ref(), &[])?;
                symbol.apply_module_style(&part.module_style)?;
                devices.push((part, symbol));
            }
        }
        let adjusted = devices.iter().map(|(device, template)| drawing_template(device, template, plan))
            .collect::<Result<Vec<_>>>()?;
        let blocks = devices.iter().zip(&adjusted).map(|((device, template), adjusted)|
            Block::new(device, adjusted.as_ref().unwrap_or(template), plan)).collect::<Result<Vec<_>>>()?;
        ensure!(!blocks.is_empty(), "图页 {} 缺少配件", sheet.id);
        let edge = if sheet.photo.is_some() { 394.0 } else { 810.0 };
        for (block, ((x, y), scale)) in blocks.iter().zip(layout(&blocks, (edge - 32.0, 430.0), &sheet.id)?) {
            draw_device(&mut page, (32.0 + x, 108.0 + y), block, scale, plan)?;
        }
        if let Some(photo) = &sheet.photo { draw_sheet_photo(&mut page, photo, plan)?; }
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}" height="{}" viewBox="0 0 {} {}">{}</svg>"#, PAGE.0, PAGE.1, PAGE.0, PAGE.1, page.0);
        // Validate the actual text, including symbol labels, before either exporter runs.
        let mut labels = Vec::new();
        collect_text(&xmltree::Element::parse(svg.as_bytes())?, &mut labels);
        for label in &labels {
            if let Some(c) = label.chars().find(|&c| {
                c != ' ' && (c.is_control() || glyph(c).and_then(|(face, id)| face.glyph_bounding_box(id)).is_none())
            }) {
                bail!("图页 {} 的图面字体不支持字符 {c:?} (U+{:04X})，文字 {label:?}", sheet.id, c as u32);
            }
        }
        Ok(Page {
            title: format!("{} · 第 {} 页", plan.title, number + 1),
            project_title: plan.title.clone(),
            source: plan.source.clone(),
            description: labels.join("\n"),
            svg,
        })
    }).collect()
}

fn tree(page: &Page) -> Result<usvg::Tree> {
    static FONTS: OnceLock<std::sync::Arc<usvg::fontdb::Database>> = OnceLock::new();
    let fontdb = FONTS.get_or_init(|| {
        let mut database = usvg::fontdb::Database::new();
        database.load_font_data(FONT_BYTES.to_vec());
        database.load_font_data(EXTRA_FONT_BYTES.to_vec());
        database.set_sans_serif_family(FONT_NAME);
        database.set_monospace_family(FONT_NAME);
        std::sync::Arc::new(database)
    });
    let options = usvg::Options {
        font_family: FONT_NAME.into(),
        fontdb: fontdb.clone(),
        ..Default::default()
    };
    usvg::Tree::from_str(&page.svg, &options).context("无法处理 SVG 图面")
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn stage(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(parent(path))?;
    file.write_all(bytes)?;
    Ok(file)
}

fn collect_text(element: &xmltree::Element, output: &mut Vec<String>) {
    if element.name == "text"
        && let Some(content) = element.get_text()
    {
        output.push(content.into_owned());
    }
    for child in element
        .children
        .iter()
        .filter_map(xmltree::XMLNode::as_element)
    {
        collect_text(child, output);
    }
}

pub fn write_svg(pages: &[Page], output: &Path, input: &Path) -> Result<Vec<PathBuf>> {
    let stem = output
        .file_stem()
        .context("输出路径缺少文件名")?
        .to_string_lossy();
    let paths: Vec<_> = (0..pages.len())
        .map(|number| {
            if pages.len() == 1 {
                output.to_path_buf()
            } else {
                output.with_file_name(format!(
                    "{stem}-p{:02}.{}",
                    number + 1,
                    output.extension().unwrap().to_string_lossy()
                ))
            }
        })
        .collect();
    for path in &paths {
        ensure!(
            !crate::same_path(input, path),
            "输出路径与输入工程冲突 {}",
            path.display()
        );
        if let Some(kind) = output_file_type(path)? {
            ensure!(
                kind.is_file() || kind.is_symlink(),
                "输出路径应为文件 {}",
                path.display()
            );
        }
    }
    let mut staged = Vec::new();
    for (page, path) in pages.iter().zip(&paths) {
        let mut svg = tree(page)?.to_string(&usvg::WriteOptions::default());
        let start = svg.find('>').context("生成 SVG 缺少根元素")? + 1;
        svg.insert_str(
            start,
            &format!(
                "<title>{}</title><desc>{}</desc>",
                escaped(&page.title),
                escaped(&page.description)
            ),
        );
        staged.push(stage(path, svg.as_bytes())?);
    }
    if paths.len() == 1 {
        staged.pop().unwrap().persist(&paths[0])?;
    } else {
        publish_pages(&paths, staged)?;
    }
    Ok(paths)
}

fn output_file_type(path: &Path) -> Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("无法检查输出路径 {}", path.display())),
    }
}

fn publish_pages(paths: &[PathBuf], staged: Vec<tempfile::NamedTempFile>) -> Result<()> {
    let backups = tempfile::tempdir_in(parent(&paths[0]))?;
    let mut committed = Vec::new();
    let result = (|| -> Result<()> {
        for (index, (path, temporary)) in paths.iter().zip(staged).enumerate() {
            let backup = match output_file_type(path)? {
                Some(kind) => {
                    ensure!(
                        kind.is_file() || kind.is_symlink(),
                        "输出路径应为文件 {}",
                        path.display()
                    );
                    let backup = backups.path().join(index.to_string());
                    fs::rename(path, &backup)?;
                    Some(backup)
                }
                None => None,
            };
            committed.push((path, backup, false));
            temporary.persist(path)?;
            committed.last_mut().unwrap().2 = true;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for (path, backup, written) in committed.into_iter().rev() {
            let restored = (|| -> std::io::Result<()> {
                if written {
                    fs::remove_file(path)?;
                }
                if let Some(backup) = backup {
                    fs::rename(backup, path)?;
                }
                Ok(())
            })();
            if let Err(rollback) = restored {
                failures.push(format!("{}: {rollback}", path.display()));
            }
        }
        if !failures.is_empty() {
            let recovery = backups.keep();
            return Err(error).context(format!(
                "恢复输出失败，备份位于 {}。{}",
                recovery.display(),
                failures.join(", ")
            ));
        }
        return Err(error);
    }
    Ok(())
}

pub fn write_pdf(pages: &[Page], output: &Path) -> Result<()> {
    let mut alloc = Ref::new(1);
    let catalog = alloc.bump();
    let page_tree = alloc.bump();
    let info = alloc.bump();
    let ids: Vec<_> = pages.iter().map(|_| alloc.bump()).collect();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(page_tree);
    pdf.pages(page_tree)
        .kids(ids.iter().copied())
        .count(ids.len() as i32);
    if let Some(first) = pages.first() {
        pdf.document_info(info)
            .title(TextStr(&first.project_title))
            .subject(TextStr(&first.source));
    }
    let form_name = Name(b"Wiring");
    for (id, page) in ids.into_iter().zip(pages) {
        let svg = tree(page)?;
        let (chunk, form) = svg2pdf::to_chunk(&svg, ConversionOptions::default())
            .map_err(|error| anyhow::anyhow!("无法转换 SVG 为矢量 PDF：{error:?}"))?;
        let mut mapping = HashMap::new();
        let chunk = chunk.renumber(|old| *mapping.entry(old).or_insert_with(|| alloc.bump()));
        let form = mapping[&form];
        let content_id = alloc.bump();
        let mut content = Content::new();
        content
            .transform([PAGE.0, 0.0, 0.0, PAGE.1, 0.0, 0.0])
            .x_object(form_name);
        let mut writer = pdf.page(id);
        writer
            .parent(page_tree)
            .media_box(Rect::new(0.0, 0.0, PAGE.0, PAGE.1))
            .contents(content_id);
        writer.resources().x_objects().pair(form_name, form);
        writer.finish();
        pdf.stream(content_id, &content.finish());
        pdf.extend(&chunk);
    }
    stage(output, &pdf.finish())?.persist(output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxed_ordinary_leads_reflow_pins_and_leave_both_modules_straight() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/中盛模块样式/黑白线框/project.json");
        let plan = crate::project::load(&path)?;
        assert!(plan.lead_groups.is_empty());
        let (device, original) = &plan.devices[1];
        let reflowed = drawing_template(device, original, &plan)?.context("没有重排采集模块")?;
        let gap = |template: &Template| -> f32 {
            let y = |pin| {
                template
                    .anchors
                    .iter()
                    .find(|anchor| anchor.pin == pin)
                    .unwrap()
                    .y
            };
            y("V1-") - y("V1+")
        };
        assert!(gap(&reflowed) > gap(original));
        let pages = compose(&plan)?;
        let svg = xmltree::Element::parse(pages[0].svg.as_bytes())?;
        let leads: Vec<_> = svg
            .children
            .iter()
            .filter_map(xmltree::XMLNode::as_element)
            .filter(|node| {
                node.attributes
                    .get("stroke-width")
                    .is_some_and(|width| width == "1.05")
            })
            .collect();
        assert_eq!(leads.len(), plan.members.len());
        assert!(
            leads
                .iter()
                .all(|line| line.name == "line" && line.attributes["y1"] == line.attributes["y2"])
        );
        Ok(())
    }

    #[test]
    fn derived_svg_paths_cannot_replace_the_project() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let output = directory.path().join("wiring.svg");
        let input = directory.path().join("wiring-p01.svg");
        fs::write(&input, "project input")?;
        let pages: Vec<_> = (0..2)
            .map(|_| Page {
                title: String::new(),
                project_title: String::new(),
                source: String::new(),
                description: String::new(),
                svg: String::new(),
            })
            .collect();
        let error = write_svg(&pages, &output, &input).unwrap_err();
        assert!(error.to_string().contains("输出路径与输入工程冲突"));
        assert_eq!(fs::read_to_string(input)?, "project input");
        assert!(!directory.path().join("wiring-p02.svg").exists());
        Ok(())
    }

    #[test]
    fn failed_publish_restores_replaced_pages_and_removes_new_pages() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let paths: Vec<_> = (1..=3)
            .map(|i| directory.path().join(format!("wiring-p{i:02}.svg")))
            .collect();
        fs::write(&paths[0], "previous page")?;
        fs::create_dir(&paths[2])?;
        let staged = paths
            .iter()
            .map(|path| stage(path, b"new page"))
            .collect::<Result<Vec<_>>>()?;
        assert!(publish_pages(&paths, staged).is_err());
        assert_eq!(fs::read_to_string(&paths[0])?, "previous page");
        assert!(!paths[1].exists());
        assert!(paths[2].is_dir());
        Ok(())
    }

    #[test]
    fn mixed_leads_keep_pin_height_until_component_captions_need_room() -> Result<()> {
        let template = crate::library::load("电阻@1", None, None, ACCENT)?;
        let [near, far] = template.component_anchors().unwrap();
        let anchor = &template.anchors[near];
        let ordinary = || Lead {
            anchor,
            name: "PS1-1",
            component: None,
            label_style: None,
        };
        let attached = || Lead {
            anchor,
            name: "DUT-TP1",
            label_style: None,
            component: Some(InlinePart {
                template: &template,
                near: anchor,
                far: &template.anchors[far],
                caption: Caption::fields(&[("R1 电阻 1 kΩ", 0)], " ", COMPONENT_FONT),
                scale_override: None,
            }),
        };
        let leads = [ordinary(), attached(), ordinary(), attached()];
        let straight = [60.0, 68.3, 76.6, 98.225];
        assert_eq!(
            lead_rows(&leads, straight.into_iter(), 55.0, 140.0, 9.0, 8.0),
            straight
        );

        let close = [60.0, 68.3, 76.6, 85.0];
        let rows = lead_rows(&leads, close.into_iter(), 55.0, 140.0, 9.0, 8.0);
        assert_eq!(&rows[..3], &close[..3]);
        assert!(rows[3] > close[3]);
        Ok(())
    }

    #[test]
    fn feedback_group_straightens_leads_by_spacing_the_module_pins() -> Result<()> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let plan = crate::project::load(&project)?;
        let (device, original) = &plan.devices[0];
        let adjusted = reflow_template(device, original, &plan)?.context("缺少重排后的符号")?;
        assert!(adjusted.size.1 > original.size.1);
        let block = Block::new(device, &adjusted, &plan)?;
        let side = block.group_sides[1].as_ref().context("缺少引线组")?;
        let minimum = adjusted.public["min_scale"].as_f64().unwrap() as f32;
        assert!(side.minimum_scale()? <= minimum + 0.001);

        let pages = compose(&plan)?;
        let svg = &pages[0].svg;
        assert!(!svg.contains("<polyline"));
        assert!(svg.contains("matrix(0 1 -1 0 0 0)"));
        assert_eq!(svg.matches(r#"r="1.8" fill="#).count(), 2);
        assert_eq!(
            plan.nets["M1-A1+"],
            serde_json::json!(["M1.A1+", "R1.2", "C1.1"])
        );
        Ok(())
    }

    #[test]
    fn fixed_module_scale_survives_pin_reflow_and_page_layout() -> Result<()> {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(sample)?)?;
        project["instances"][0]["module_scale"] = serde_json::json!(0.6);
        let temporary = tempfile::tempdir()?;
        let path = temporary.path().join("project.json");
        std::fs::write(&path, serde_json::to_vec(&project)?)?;
        let plan = crate::project::load(&path)?;
        let (device, original) = &plan.devices[0];
        let adjusted = drawing_template(device, original, &plan)?.context("缺少重排后的符号")?;
        assert!(adjusted.size.1 > original.size.1);
        let pages = compose(&plan)?;
        assert!(pages[0].svg.contains("scale(0.6 0.6)"));
        assert!(!pages[0].svg.contains("<polyline"));

        for (scale, message) in [(8.0, "图页 P01"), (1e-8, "图纸坐标精度")] {
            project["instances"][0]["module_scale"] = serde_json::json!(scale);
            std::fs::write(&path, serde_json::to_vec(&project)?)?;
            let error = compose(&crate::project::load(&path)?)
                .err()
                .context("无法绘制的固定比例应拒绝排版")?;
            assert!(error.to_string().contains(message));
            assert!(error.to_string().contains("module_scale"));
        }
        Ok(())
    }

    #[test]
    fn grouped_top_and_bottom_pins_draw_vertical_series_and_horizontal_bridge() -> Result<()> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut plan = crate::project::load(&project)?;
        for (side, y) in [(Side::Top, 2.0), (Side::Bottom, 68.0)] {
            let template = &mut plan.devices[0].1;
            template.adjustable_pins = false;
            template.size = (310.0, 70.0);
            let mut artwork = String::from(
                r##"<svg viewBox="0 0 310 70"><rect x="5" y="7" width="300" height="56" fill="#fff" stroke="#1c5c94"/>"##,
            );
            for (i, pin) in ["A1+", "A1-", "A2+", "A2-"].into_iter().enumerate() {
                let anchor = template
                    .anchors
                    .iter_mut()
                    .find(|anchor| anchor.pin == pin)
                    .unwrap();
                (anchor.x, anchor.y, anchor.side) = (10.0 + i as f32 * 95.0, y, side);
                let inside = if side == Side::Top { 7.0 } else { 63.0 };
                write!(
                    artwork,
                    r##"<line x1="{}" y1="{y}" x2="{}" y2="{inside}" stroke="#1c5c94"/>"##,
                    anchor.x, anchor.x
                )?;
            }
            artwork.push_str("</svg>");
            template.asset = Asset::Symbol(artwork);
            let pages = compose(&plan)?;
            let svg = &pages[0].svg;
            assert!(!svg.contains("<polyline"));
            let series = if side == Side::Top {
                "matrix(0 1 -1 0 0 0)"
            } else {
                "matrix(0 -1 1 0 0 0)"
            };
            assert_eq!(svg.matches(series).count(), 2);
            assert_eq!(svg.matches("matrix(1 0 0 1 0 0)").count(), 1);
        }
        Ok(())
    }

    #[test]
    fn rotating_a_tall_module_fits_the_page_and_preserves_the_nets() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        project["instances"][0]["layout"] = serde_json::json!({"height": 500});
        let temp = tempfile::NamedTempFile::new()?;
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let tall = crate::project::load(temp.path())?;
        assert!(compose(&tall).is_err());

        project["instances"][0]["rotation"] = serde_json::json!(90);
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let rotated = crate::project::load(temp.path())?;
        let (device, template) = &rotated.devices[0];
        let oriented = drawing_template(device, template, &rotated)?.context("缺少旋转符号")?;
        assert!(oriented.size.0 >= 500.0 && oriented.size.1 < 500.0);
        assert!(
            oriented
                .anchors
                .iter()
                .any(|anchor| anchor.pin == "A1+" && anchor.side == Side::Bottom)
        );
        let pages = compose(&rotated)?;
        assert!(!pages[0].svg.contains("<polyline"));
        assert_eq!(tall.nets, rotated.nets);
        Ok(())
    }

    #[test]
    fn turning_a_long_note_fits_the_page_without_turning_the_part_identity() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let note = "10 kΩ / 1% / Noise filter / Noise filter / Noise filter / CH1";
        project["instances"][0]["layout"] = serde_json::json!({"width": 550});
        project["instances"][1]["note"] = serde_json::json!(note);
        let temp = tempfile::NamedTempFile::new()?;
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let horizontal = crate::project::load(temp.path())?;
        assert!(compose(&horizontal).is_err());

        project["instances"][1]["note_rotation"] = serde_json::json!(90);
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let vertical = crate::project::load(temp.path())?;
        let pages = compose(&vertical)?;
        assert!(pages[0].svg.contains("rotate(90)"));
        assert!(pages[0].svg.contains(">R1</text>"));
        assert!(pages[0].svg.contains(">电阻</text>"));
        assert_eq!(horizontal.nets, vertical.nets);
        Ok(())
    }

    #[test]
    fn mounted_captions_follow_the_axis_and_module_titles_stay_horizontal() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        project["text_rotation"] = serde_json::json!("follow");
        project["instances"][0]["rotation"] = serde_json::json!(90);
        project["instances"][1]["reference_rotation"] = serde_json::json!(0);
        let temp = tempfile::NamedTempFile::new()?;
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let plan = crate::project::load(temp.path())?;
        let pages = compose(&plan)?;
        let svg = &pages[0].svg;
        let rotated: Vec<_> = svg
            .split("rotate(90)")
            .skip(1)
            .filter_map(|part| part.split("</g>").next())
            .collect();
        assert!(
            rotated
                .iter()
                .any(|part| part.contains(">电阻 10 kΩ</text>"))
        );
        for label in ["M1   中盛电压采集模块", "2通道", "R1", "C1 电容 100 nF"] {
            let text = format!(">{label}</text>");
            assert!(svg.contains(&text) && !rotated.iter().any(|part| part.contains(&text)));
        }
        assert!(!svg.contains("rotate(180)") && !svg.contains("rotate(270)"));
        Ok(())
    }

    #[test]
    fn net_labels_follow_the_last_segment_with_per_net_override() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        project["instances"][0]["rotation"] = serde_json::json!(90);
        project["net_label_rotation"] = serde_json::json!("follow");
        project["nets"][1]["label_rotation"] = serde_json::json!("horizontal");
        let temp = tempfile::NamedTempFile::new()?;
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        let plan = crate::project::load(temp.path())?;
        let pages = compose(&plan)?;
        let svg = &pages[0].svg;
        let labels: Vec<_> = svg
            .split("rotate(90)")
            .skip(1)
            .filter_map(|part| part.split("</g>").next())
            .collect();
        assert_eq!(
            labels
                .iter()
                .filter(|part| part.contains(">DUT-TP21A</text>"))
                .count(),
            2
        );
        assert!(labels.iter().any(|part| part.contains(">DUT-J1-25</text>")));
        assert!(svg.contains(">DUT-J1-26</text>"));
        assert!(!labels.iter().any(|part| part.contains(">DUT-J1-26</text>")));
        Ok(())
    }

    #[test]
    fn boxed_net_labels_join_leads_and_preserve_the_netlist() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/网络标签/project.json");
        let plan = crate::project::load(&path)?;
        let pages = compose(&plan)?;
        let svg = xmltree::Element::parse(pages[0].svg.as_bytes())?;
        let labels: Vec<_> = svg
            .children
            .iter()
            .filter_map(xmltree::XMLNode::as_element)
            .filter(|element| element.name == "rect" && element.attributes.contains_key("rx"))
            .collect();
        assert_eq!(labels.len(), 4);
        for label in labels {
            let number = |field: &str| label.attributes[field].parse::<f32>().unwrap();
            let (x, y, w, h) = (number("x"), number("y"), number("width"), number("height"));
            let half_stroke = number("stroke-width") / 2.0;
            let target_y = y + h / 2.0;
            assert!(
                svg.children
                    .iter()
                    .filter_map(xmltree::XMLNode::as_element)
                    .any(|element| {
                        if element.name != "polyline" {
                            return false;
                        }
                        let Some((end_x, end_y)) = element.attributes["points"]
                            .split_whitespace()
                            .last()
                            .and_then(|point| point.split_once(','))
                        else {
                            return false;
                        };
                        let (end_x, end_y) =
                            (end_x.parse::<f32>().unwrap(), end_y.parse::<f32>().unwrap());
                        (end_y - target_y).abs() < 0.01
                            && ((end_x - (x - half_stroke)).abs() < 0.01
                                || (end_x - (x + w + half_stroke)).abs() < 0.01)
                    })
            );
        }
        let mut project: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        project.as_object_mut().unwrap().remove("net_label_style");
        for net in project["nets"].as_array_mut().unwrap() {
            net.as_object_mut().unwrap().remove("label_style");
        }
        let temp = tempfile::NamedTempFile::new()?;
        std::fs::write(temp.path(), serde_json::to_vec(&project)?)?;
        assert_eq!(plan.nets, crate::project::load(temp.path())?.nets);
        Ok(())
    }

    #[test]
    fn module_styles_from_project_keep_shared_template_anchors() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/器件样式预览/project-module-style.json");
        let plan = crate::project::load(&path)?;
        let [(first, flat), (second, rounded)] = plan.devices.as_slice() else {
            panic!("示例需要两个模块实例");
        };
        assert_eq!(first.template, second.template);
        let original = crate::library::load(&first.template, None, None, &plan.internal)?;
        for template in [flat, rounded] {
            assert_eq!(template.size, original.size);
            assert!(
                template
                    .anchors
                    .iter()
                    .zip(&original.anchors)
                    .all(|(a, b)| {
                        (a.pin.as_str(), a.x, a.y, a.side) == (b.pin.as_str(), b.x, b.y, b.side)
                    })
            );
        }
        let pages = compose(&plan)?;
        assert_eq!(pages.len(), 1);
        for color in ["#FFF7B2", "#A00000", "#E6F1FF", "#4078A5", "#21577F"] {
            assert!(pages[0].svg.contains(color), "{color}");
        }
        assert_eq!(plan.nets["VOUT2+"], serde_json::json!(["PS2.+V"]));
        Ok(())
    }
}
