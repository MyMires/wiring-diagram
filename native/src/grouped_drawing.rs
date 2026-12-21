use std::collections::HashSet;

use super::*;
use crate::library::PinClearance;
use crate::project::{InlineLink, LeadGroup};

pub(super) fn inline_part<'a>(
    plan: &'a Plan,
    link: &InlineLink,
    direction: Option<(bool, bool)>,
    stacked: bool,
) -> Result<InlinePart<'a>> {
    let (device, template) = &plan.devices[link.device];
    let near = &template.anchors[link.near];
    let far = &template.anchors[link.far];
    let angle = direction.map_or(0, |(vertical, forward)| {
        artwork_angle(near, far, vertical, forward)
    });
    Ok(InlinePart {
        template,
        near,
        far,
        caption: component_caption(device, template, angle, stacked)?,
        scale_override: device.component_scale,
    })
}

fn artwork_angle(near: &Anchor, far: &Anchor, vertical: bool, forward: bool) -> u16 {
    let reversed = forward != (far.x > near.x);
    90 * u16::from(vertical) + 180 * u16::from(reversed)
}

fn vertical(side: Side) -> bool {
    matches!(side, Side::Top | Side::Bottom)
}

fn reverse(side: Side) -> bool {
    matches!(side, Side::Left | Side::Top)
}

pub(super) fn lead_orientation(side: Side) -> (bool, bool) {
    (vertical(side), !reverse(side))
}

const SERIES_SLOT_PADDING: f32 = 12.0;
const BRIDGE_SPAN_PADDING: f32 = 4.0;
const MIN_BRIDGE_AXIS_RATIO: f32 = 0.65;
const CAPTION_LINE_STEP: f32 = 12.0;

fn part_axis_extent(part: &InlinePart<'_>) -> f32 {
    let mid = (part.near.x + part.far.x) / 2.0;
    2.0 * mid.max(part.template.size.0 - mid) * part.scale()
}

fn vertical_caption_height(part: &InlinePart<'_>) -> f32 {
    if part.caption.has_rotation() {
        part.caption.height()
    } else if part.caption.second_line.is_empty() {
        COMPONENT_FONT
    } else {
        COMPONENT_FONT + CAPTION_LINE_STEP
    }
}

fn minimum_vertical_bridge_span(part: &InlinePart<'_>) -> f32 {
    // An explicit scale reserves room for the full bridge instead of compressing its axis.
    let ratio = if part.scale_override.is_some() {
        1.0
    } else {
        MIN_BRIDGE_AXIS_RATIO
    };
    (part_axis_extent(part) * ratio).max(vertical_caption_height(part)) + BRIDGE_SPAN_PADDING
}

fn part_size(part: &InlinePart<'_>, vertical: bool) -> (f32, Point) {
    let along = part_axis_extent(part);
    let cross = part.near.y.max(part.template.size.1 - part.near.y) * part.scale();
    let caption = part.caption.width();
    if vertical {
        (
            along.max(vertical_caption_height(part)) + SERIES_SLOT_PADDING,
            (cross, cross + 5.0 + caption),
        )
    } else {
        (
            along.max(caption) + SERIES_SLOT_PADDING,
            (cross, cross + part.caption_depth()),
        )
    }
}

struct Lane<'a> {
    anchor: &'a Anchor,
    name: &'a str,
    label_vertical: bool,
    style: Option<&'a crate::project::LabelStyle>,
    parts: Vec<InlinePart<'a>>,
    centers: Vec<f32>,
    end: f32,
    extents: Point,
}

impl<'a> Lane<'a> {
    fn new(
        anchor: &'a Anchor,
        (name, label_vertical, style): (&'a str, bool, Option<&'a crate::project::LabelStyle>),
        parts: Vec<InlinePart<'a>>,
        start: f32,
        branch: Option<(usize, f32)>,
        vertical: bool,
        font: f32,
    ) -> Self {
        let label = if let Some(label) = label_box(name, font, style) {
            let (w, h) = label.size(label_vertical);
            if vertical { w } else { h }
        } else if vertical && !label_vertical {
            width(name, font)
        } else {
            font
        };
        let mut extents = (label / 2.0, label / 2.0);
        let mut centers = Vec::with_capacity(parts.len());
        let mut end = start;
        for (stage, part) in parts.iter().enumerate() {
            if let Some((_, distance)) = branch.filter(|(at, _)| *at == stage) {
                end = distance;
            }
            let (span, (before, after)) = part_size(part, vertical);
            centers.push(end + span / 2.0);
            end += span;
            extents = (extents.0.max(before), extents.1.max(after));
        }
        if let Some((_, distance)) = branch.filter(|(at, _)| *at == parts.len()) {
            end = distance;
        }
        Self {
            anchor,
            name,
            label_vertical,
            style,
            parts,
            centers,
            end: end + 7.0,
            extents,
        }
    }

    fn depth(&self, vertical: bool, font: f32) -> f32 {
        if let Some(label) = label_box(self.name, font, self.style) {
            let (w, h) = label.size(self.label_vertical);
            return self.end + if vertical { h } else { w } + 5.0;
        }
        self.end
            + 5.0
            + if vertical && !self.label_vertical {
                font
            } else {
                width(self.name, font)
            }
    }
}

struct Branch<'a> {
    part: InlinePart<'a>,
    lanes: [usize; 2],
    distance: f32,
    caption_left: bool,
    caption_outward: bool,
    caption_shared: bool,
}

pub(super) struct GroupSide<'a> {
    side: Side,
    lanes: Vec<Lane<'a>>,
    branches: Vec<Branch<'a>>,
    gaps: Vec<f32>,
    pub depth: f32,
    margin: f32,
}

impl<'a> GroupSide<'a> {
    pub fn new(
        side: Side,
        leads: &[Lead<'a>],
        groups: &[&'a LeadGroup],
        plan: &'a Plan,
        font: f32,
        spacing: f32,
    ) -> Result<Self> {
        let vertical = vertical(side);
        let label = |name: &'a str| {
            (
                name,
                vertical && plan.following_net_labels.contains(name),
                plan.net_label_styles.get(name),
            )
        };
        let selected: HashSet<_> = groups
            .iter()
            .flat_map(|group| &group.runs)
            .map(|run| run.pin.as_str())
            .collect();
        let mut lanes: Vec<_> = leads
            .iter()
            .map(|lead| {
                (!selected.contains(lead.anchor.pin.as_str())).then(|| {
                    Lane::new(
                        lead.anchor,
                        label(lead.name),
                        lead.component.iter().cloned().collect(),
                        20.0,
                        None,
                        vertical,
                        font,
                    )
                })
            })
            .collect();
        let mut depth = lanes
            .iter()
            .flatten()
            .map(|lane| lane.depth(vertical, font))
            .reduce(f32::max)
            .unwrap_or(14.0);
        let mut branches = Vec::new();
        let mut occupied = HashSet::new();
        for group in groups {
            let indices: Vec<_> = group
                .runs
                .iter()
                .map(|run| {
                    leads
                        .iter()
                        .position(|lead| lead.anchor.pin == run.pin)
                        .unwrap()
                })
                .collect();
            let first = *indices.iter().min().unwrap();
            let last = *indices.iter().max().unwrap();
            ensure!(
                (first..=last).all(|index| occupied.insert(index)),
                "同侧引线组的管脚范围不能交叠"
            );
            let parts = group
                .runs
                .iter()
                .map(|run| {
                    run.parts
                        .iter()
                        .map(|part| inline_part(plan, part, Some(lead_orientation(side)), false))
                        .collect::<Result<Vec<_>>>()
                })
                .collect::<Result<Vec<_>>>()?;
            let mut start = 20.0_f32;
            let boundary = if let Some((link, stages)) = &group.bridge {
                // Reserve space only for the leads that the bridge crosses.
                start = lanes[first..=last]
                    .iter()
                    .flatten()
                    .map(|lane| lane.depth(vertical, font) + 6.0)
                    .fold(start, f32::max);
                let mut part = inline_part(
                    plan,
                    link,
                    Some((!vertical, indices[1] > indices[0])),
                    !vertical,
                )?;
                let prefix = parts
                    .iter()
                    .zip(stages)
                    .map(|(parts, &stage)| {
                        parts[..stage]
                            .iter()
                            .map(|part| part_size(part, vertical).0)
                            .sum::<f32>()
                    })
                    .fold(0.0, f32::max);
                let mut caption_shared = false;
                if !vertical && !part.caption.has_rotation() {
                    let line = [&part.caption.text, &part.caption.second_line]
                        .into_iter()
                        .filter(|text| !text.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" ");
                    let line_width = width(&line, COMPONENT_FONT);
                    // Each bridge stage points to the first series slot beyond the junction.
                    caption_shared = parts.iter().zip(stages).all(|(chain, stage)| {
                        chain
                            .get(*stage)
                            .is_some_and(|next| line_width <= part_size(next, false).0)
                    });
                    if caption_shared {
                        part.caption.text = line;
                        part.caption.second_line.clear();
                    }
                }
                let (_, (mut before, mut after)) = part_size(&part, !vertical);
                let mut caption_left = false;
                let mut caption_outward = false;
                let mut end_padding = 4.0;
                if caption_shared {
                    caption_left = reverse(side);
                    caption_outward = true;
                    after = before;
                    // Start the series column at the caption's leading edge.
                    end_padding = 5.0;
                } else if !vertical && !part.caption.has_rotation() {
                    let caption_width = after - before;
                    let inward_shift = (caption_width + 4.0 - start).max(0.0);
                    let can_use_inward = prefix == 0.0
                        && lanes[first..=last].iter().all(Option::is_none)
                        && inward_shift < caption_width - SERIES_SLOT_PADDING / 2.0;
                    if can_use_inward {
                        start += inward_shift;
                        after = before;
                        caption_left = !reverse(side);
                    } else {
                        caption_left = reverse(side);
                        caption_outward = true;
                        // The following series slot already has half its padding before the artwork.
                        end_padding -= SERIES_SLOT_PADDING / 2.0;
                    }
                } else if reverse(side) {
                    std::mem::swap(&mut before, &mut after);
                }
                let distance = start + prefix + before + 4.0;
                branches.push(Branch {
                    part,
                    lanes: [indices[0], indices[1]],
                    distance,
                    caption_left,
                    caption_outward,
                    caption_shared,
                });
                Some((stages, distance + after + end_padding))
            } else {
                None
            };
            for (i, ((&index, run), chain)) in
                indices.iter().zip(&group.runs).zip(parts).enumerate()
            {
                let lane = Lane::new(
                    leads[index].anchor,
                    label(&run.end),
                    chain,
                    start,
                    boundary.map(|(stages, end)| (stages[i], end)),
                    vertical,
                    font,
                );
                depth = depth.max(lane.depth(vertical, font));
                lanes[index] = Some(lane);
            }
        }
        let lanes: Vec<_> = lanes.into_iter().map(Option::unwrap).collect();
        let compact_rows = !vertical && !branches.is_empty();
        let mut gaps: Vec<_> = lanes
            .windows(2)
            .map(|pair| {
                let row_padding = if compact_rows {
                    2.0
                } else if groups.is_empty() {
                    if pair.iter().any(|lane| {
                        !lane.parts.is_empty() || label_box(lane.name, font, lane.style).is_some()
                    }) {
                        2.0
                    } else {
                        1.0
                    }
                } else {
                    4.0
                };
                spacing.max(pair[0].extents.1 + pair[1].extents.0 + row_padding)
            })
            .collect();
        for branch in &branches {
            let [mut first, mut last] = branch.lanes;
            if first > last {
                std::mem::swap(&mut first, &mut last);
            }
            let minimum = if compact_rows {
                let symbol = minimum_vertical_bridge_span(&branch.part);
                if branch.caption_shared {
                    // A shared caption sits between the artwork and text of the two endpoint lanes.
                    let text = lanes[first].extents.1
                        + lanes[last].extents.0
                        + vertical_caption_height(&branch.part)
                        + BRIDGE_SPAN_PADDING;
                    symbol.max(text)
                } else {
                    symbol
                }
            } else {
                part_size(&branch.part, false).0
            };
            let extra =
                (minimum - gaps[first..last].iter().sum::<f32>()).max(0.0) / (last - first) as f32;
            for gap in &mut gaps[first..last] {
                *gap += extra;
            }
        }
        Ok(Self {
            side,
            lanes,
            branches,
            gaps,
            depth,
            margin: if groups.is_empty() { 2.0 } else { 4.0 },
        })
    }

    fn positions(&self, scale: f32) -> Vec<f32> {
        self.lanes
            .iter()
            .map(|lane| {
                (if vertical(self.side) {
                    lane.anchor.x
                } else {
                    lane.anchor.y
                }) * scale
            })
            .collect()
    }

    pub fn minimum_scale(&self) -> Result<f32> {
        let positions = self.positions(1.0);
        let mut required = 0.0_f32;
        for (pair, gap) in positions.windows(2).zip(&self.gaps) {
            ensure!(pair[1] > pair[0], "同侧管脚锚点重合，无法直出引线");
            required = required.max(gap / (pair[1] - pair[0]));
        }
        Ok(required)
    }

    pub fn clearances(&self, scale: f32) -> impl Iterator<Item = PinClearance<'a>> + '_ {
        self.lanes
            .windows(2)
            .zip(&self.gaps)
            .map(move |(pair, gap)| {
                (
                    pair[0].anchor.pin.as_str(),
                    pair[1].anchor.pin.as_str(),
                    (gap + 0.01) / scale,
                )
            })
    }

    pub fn overflow(&self, scale: f32, span: f32) -> Point {
        self.positions(scale).into_iter().zip(&self.lanes).fold(
            (0.0, 0.0),
            |(before, after), (position, lane)| {
                (
                    before.max(self.margin - position + lane.extents.0),
                    after.max(position + lane.extents.1 + self.margin - span * scale),
                )
            },
        )
    }

    pub fn draw(
        &self,
        page: &mut Canvas,
        frame: Box2,
        scale: f32,
        offset: f32,
        font: f32,
        color: &str,
    ) -> Result<()> {
        let positions = self.positions(scale);
        let vertical = vertical(self.side);
        let sign = if reverse(self.side) { -1.0 } else { 1.0 };
        let edge = match self.side {
            Side::Left => frame.x,
            Side::Right => frame.right(),
            Side::Top => frame.y,
            Side::Bottom => frame.bottom(),
        };
        let point = |u, v| {
            let along = edge + sign * u;
            if vertical {
                (frame.x + v, along)
            } else {
                (along, frame.y + v)
            }
        };
        for (lane, &row) in self.lanes.iter().zip(&positions) {
            let (x, y) = (lane.anchor.x * scale, lane.anchor.y * scale);
            let mut cursor = (frame.x + x, frame.y + y);
            for (part, &center) in lane.parts.iter().zip(&lane.centers) {
                let half = part_size(part, vertical).0 / 2.0;
                let (near, far) = (offset + center - half, offset + center + half);
                page.line(cursor, point(near, row), color, WIRE_WIDTH);
                draw_part(
                    page,
                    part,
                    point(near, row),
                    point(far, row),
                    part.scale(),
                    (false, 0.0),
                    color,
                )?;
                cursor = point(far, row);
            }
            let end = offset + lane.end;
            page.line(cursor, point(end, row), color, WIRE_WIDTH);
            if let (Some(style), Some(label)) = (lane.style, label_box(lane.name, font, lane.style))
            {
                let outward = if vertical { (0.0, sign) } else { (sign, 0.0) };
                draw_label_box(
                    page,
                    point(end, row),
                    outward,
                    lane.label_vertical,
                    (lane.name, font),
                    (style, color),
                    label,
                );
            } else if !lane.name.is_empty() {
                let color = lane
                    .style
                    .and_then(|style| style.text_color.as_deref())
                    .unwrap_or(color);
                let baseline = center_to_baseline(lane.name, font);
                if lane.label_vertical {
                    let (x, y) = point(end + 5.0 + width(lane.name, font) / 2.0, row);
                    write!(page.0, r#"<g transform="translate({x} {y}) rotate(90)">"#)?;
                    page.text((0.0, baseline), lane.name, font, color, Align::Middle);
                    page.0.push_str("</g>");
                } else {
                    let align = match self.side {
                        Side::Left => Align::End,
                        Side::Right => Align::Start,
                        _ => Align::Middle,
                    };
                    let (x, y) = point(end + if vertical { font / 2.0 + 4.0 } else { 5.0 }, row);
                    page.text((x, y + baseline), lane.name, font, color, align);
                }
            }
        }
        for branch in &self.branches {
            let [start, end] = branch
                .lanes
                .map(|i| point(offset + branch.distance, positions[i]));
            let axis_scale = if vertical || branch.part.scale_override.is_some() {
                branch.part.scale()
            } else {
                let span = (end.1 - start.1).abs() - BRIDGE_SPAN_PADDING;
                let ratio =
                    (span / part_axis_extent(&branch.part)).clamp(MIN_BRIDGE_AXIS_RATIO, 1.0);
                branch.part.scale() * ratio
            };
            let caption_shift = if branch.caption_outward {
                let [a, b] = branch.lanes;
                let upper = self.lanes[a.min(b)].extents.1;
                let lower = self.lanes[a.max(b)].extents.0;
                let room = ((end.1 - start.1).abs()
                    - vertical_caption_height(&branch.part)
                    - BRIDGE_SPAN_PADDING)
                    / 2.0;
                ((upper - lower) / 2.0).clamp(-room.max(0.0), room.max(0.0))
            } else {
                0.0
            };
            draw_part(
                page,
                &branch.part,
                start,
                end,
                axis_scale,
                (branch.caption_left, caption_shift),
                color,
            )?;

            for (x, y) in [start, end] {
                write!(
                    page.0,
                    r#"<circle cx="{x}" cy="{y}" r="1.8" fill="{color}"/>"#
                )?;
            }
        }
        Ok(())
    }
}

fn draw_part(
    page: &mut Canvas,
    part: &InlinePart<'_>,
    start: Point,
    end: Point,
    axis_scale: f32,
    (caption_left, caption_shift): (bool, f32),
    color: &str,
) -> Result<()> {
    let artwork = part.template.mounted_symbol(|_| true)?;
    let vertical = start.0 == end.0;
    let forward = if vertical {
        end.1 > start.1
    } else {
        end.0 > start.0
    };
    let angle = artwork_angle(part.near, part.far, vertical, forward);
    let sign = if angle < 180 { 1.0 } else { -1.0 };
    let (a, b, c, d) = if vertical {
        (0.0, sign, -sign, 0.0)
    } else {
        (sign, 0.0, 0.0, sign)
    };
    let (w, h) = part.template.size;
    let (center_x, center_y) = ((start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0);
    let mid = (part.near.x + part.far.x) / 2.0;
    let scale = part.scale();
    let (sx, sy) = if vertical {
        (scale, axis_scale)
    } else {
        (axis_scale, scale)
    };
    let (x, y) = (
        center_x - (a * mid + c * part.near.y) * sx,
        center_y - (b * mid + d * part.near.y) * sy,
    );
    let position = |(u, v): Point| (x + (a * u + c * v) * sx, y + (b * u + d * v) * sy);
    page.line(
        start,
        position((part.near.x, part.near.y)),
        color,
        WIRE_WIDTH,
    );
    page.line(position((part.far.x, part.far.y)), end, color, WIRE_WIDTH);
    let svg = artwork.svg;
    write!(
        page.0,
        r#"<g transform="translate({x} {y}) scale({sx} {sy}) matrix({a} {b} {c} {d} 0 0)" font-family="{FONT_NAME}">{svg}</g>"#
    )?;
    page.terminal_wires(&artwork.terminal_leads, position, color);
    let caption = &part.caption;
    if vertical {
        let right = x + (a * w + c * h).max(0.0) * scale;
        if caption.has_rotation() {
            caption.draw(
                page,
                (right + 5.0, center_y - caption.height() / 2.0),
                MUTED,
            );
        } else {
            let lines = [caption.text.as_str(), caption.second_line.as_str()];
            let lines = &lines[..if caption.second_line.is_empty() { 1 } else { 2 }];
            let first_y =
                center_y + caption_shift - CAPTION_LINE_STEP * (lines.len() - 1) as f32 / 2.0;
            let (label_x, align) = if caption_left {
                (x + (a * w + c * h).min(0.0) * scale - 5.0, Align::End)
            } else {
                (right + 5.0, Align::Start)
            };
            for (i, text) in lines.iter().enumerate() {
                let y = first_y
                    + i as f32 * CAPTION_LINE_STEP
                    + center_to_baseline(text, COMPONENT_FONT);
                page.text((label_x, y), text, COMPONENT_FONT, MUTED, align);
            }
        }
    } else {
        let bottom = y + (b * w + d * h).max(0.0) * scale;
        if caption.has_rotation() {
            caption.draw(
                page,
                (center_x - caption.width() / 2.0, bottom + 3.0),
                MUTED,
            );
        } else {
            page.text(
                (center_x, bottom + COMPONENT_BASELINE),
                &caption.text,
                COMPONENT_FONT,
                MUTED,
                Align::Middle,
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_scale_is_applied_to_series_and_bridge_artwork() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects");
        for (file, id) in [
            ("模块接元件/气阀检测串联/project.json", "r1"),
            ("zhongsheng-voltage/project-feedback-filter.json", "c1"),
        ] {
            let original = crate::project::load(&root.join(file))?;
            let mut project: serde_json::Value =
                serde_json::from_slice(&fs::read(root.join(file))?)?;
            let component = project["instances"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|device| device["id"] == id)
                .context("缺少组合元件")?;
            component["component_scale"] = serde_json::json!(0.6);
            let input = tempfile::NamedTempFile::new()?;
            fs::write(input.path(), serde_json::to_vec(&project)?)?;
            let scaled = crate::project::load(input.path())?;
            assert_eq!(original.nets, scaled.nets);
            let pages = compose(&scaled)?;
            assert!(pages[0].svg.contains("scale(0.6 0.6)"), "{file}");
        }
        Ok(())
    }

    #[test]
    fn vertical_bridge_can_fit_existing_rows_by_shortening_its_symbol() -> Result<()> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let plan = crate::project::load(&project)?;
        let (device, template) = &plan.devices[0];
        let adjusted = drawing_template(device, template, &plan)?;
        let block = Block::new(device, adjusted.as_ref().unwrap_or(template), &plan)?;
        let side = block.group_sides[1].as_ref().context("缺少右侧引线组")?;
        let branch = &side.branches[0];
        let caption = &branch.part.caption;
        assert!(branch.caption_shared);
        assert_eq!(caption.text, "C1 电容 100 nF");
        assert!(caption.second_line.is_empty());
        let [a, b] = branch.lanes;
        let height = side.gaps[a.min(b)..a.max(b)].iter().sum::<f32>();
        let full_span = part_axis_extent(&branch.part) + BRIDGE_SPAN_PADDING;
        assert!(height + 0.001 >= minimum_vertical_bridge_span(&branch.part));
        assert!(height < full_span);
        let scale = block.scale(0.0)?;
        let positions = side.positions(scale);
        assert!((positions[b] - positions[a]).abs() < full_span);
        let svg = &compose(&plan)?[0].svg;
        assert!(!svg.contains("<polyline"));
        Ok(())
    }

    #[test]
    fn bridge_caption_can_use_clear_space_toward_the_module() -> Result<()> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-feedback-filter.json");
        let mut data: serde_json::Value = serde_json::from_slice(&std::fs::read(project)?)?;
        data["instances"][3]["note"] = "100 nF / 100 V".into();
        data["nets"]
            .as_array_mut()
            .unwrap()
            .retain(|net| net["name"] != "DUT-TP21A");
        let project = tempfile::NamedTempFile::new()?;
        std::fs::write(project.path(), serde_json::to_vec(&data)?)?;
        let plan = crate::project::load(project.path())?;
        let (device, template) = &plan.devices[0];
        let block = Block::new(device, template, &plan)?;
        let branch = &block.group_sides[1]
            .as_ref()
            .context("缺少右侧引线组")?
            .branches[0];
        assert!(branch.caption_left);
        assert!(!branch.caption_outward);
        Ok(())
    }

    #[test]
    fn grouped_series_share_horizontal_space_with_labels_on_other_rows() -> Result<()> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/zhongsheng-voltage/project-inline.json");
        let mut data: serde_json::Value = serde_json::from_slice(&std::fs::read(project)?)?;
        data["version"] = 2.into();
        data["lead_groups"] = (1..=4)
            .map(|i| {
                data["instances"][i]
                    .as_object_mut()
                    .unwrap()
                    .remove("inline_at");
                serde_json::json!({
                    "leads": [{ "from": format!("relay.COM{i}"), "series": [format!("r{i}")] }]
                })
            })
            .collect::<Vec<_>>()
            .into();
        let project = tempfile::NamedTempFile::new()?;
        std::fs::write(project.path(), serde_json::to_vec(&data)?)?;

        let plan = crate::project::load(project.path())?;
        let (device, template) = &plan.devices[0];
        let adjusted = drawing_template(device, template, &plan)?;
        let block = Block::new(device, adjusted.as_ref().unwrap_or(template), &plan)?;
        let side = block.group_sides[1].as_ref().context("缺少右侧引线组")?;
        let series = side
            .lanes
            .iter()
            .find(|lane| lane.anchor.pin == "COM1")
            .unwrap();
        let ordinary = side
            .lanes
            .iter()
            .find(|lane| lane.anchor.pin == "NO1")
            .unwrap();
        let start = series.centers[0] - part_size(&series.parts[0], false).0 / 2.0;
        assert!(start < ordinary.depth(false, block.font_size));
        let scale = block.scale(1.0)?;
        assert!((scale - 0.90).abs() < 0.001);
        for (rows, &gap) in side.positions(scale).windows(2).zip(&side.gaps) {
            assert!(rows[1] - rows[0] >= gap);
        }
        assert!(!compose(&plan)?[0].svg.contains("<polyline"));
        Ok(())
    }
}
