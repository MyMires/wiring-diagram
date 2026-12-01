use std::collections::HashSet;

use super::*;
use crate::library::PinClearance;
use crate::project::{InlineLink, LeadGroup};

pub(super) fn inline_part<'a>(
    plan: &'a Plan,
    link: &InlineLink,
    direction: Option<(bool, bool)>,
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
        caption: component_caption(device, template, angle)?,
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

fn part_size(part: &InlinePart<'_>, vertical: bool) -> (f32, Point) {
    let (w, h) = part.template.size;
    let mid = (part.near.x + part.far.x) / 2.0;
    let along = 2.0 * mid.max(w - mid) * COMPONENT_SCALE;
    let cross = part.near.y.max(h - part.near.y) * COMPONENT_SCALE;
    let caption = part.caption.width();
    if vertical {
        let height = if part.caption.has_rotation() {
            part.caption.height()
        } else {
            COMPONENT_FONT
        };
        (along.max(height) + 12.0, (cross, cross + 5.0 + caption))
    } else {
        (
            along.max(caption) + 12.0,
            (cross, cross + part.caption_depth()),
        )
    }
}

struct Lane<'a> {
    anchor: &'a Anchor,
    name: &'a str,
    label_vertical: bool,
    parts: Vec<InlinePart<'a>>,
    centers: Vec<f32>,
    end: f32,
    extents: Point,
}

impl<'a> Lane<'a> {
    fn new(
        anchor: &'a Anchor,
        (name, label_vertical): (&'a str, bool),
        parts: Vec<InlinePart<'a>>,
        start: f32,
        branch: Option<(usize, f32)>,
        vertical: bool,
        font: f32,
    ) -> Self {
        let label = if vertical && !label_vertical {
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
            parts,
            centers,
            end: end + 7.0,
            extents,
        }
    }

    fn depth(&self, vertical: bool, font: f32) -> f32 {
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
}

pub(super) struct GroupSide<'a> {
    side: Side,
    lanes: Vec<Lane<'a>>,
    branches: Vec<Branch<'a>>,
    gaps: Vec<f32>,
    pub depth: f32,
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
        let label = |name: &'a str| (name, vertical && plan.following_net_labels.contains(name));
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
        // Leave ordinary labels before the first cross-connection, even between its two lanes.
        let base = depth + 6.0;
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
                        .map(|part| inline_part(plan, part, Some(lead_orientation(side))))
                        .collect::<Result<Vec<_>>>()
                })
                .collect::<Result<Vec<_>>>()?;
            let boundary = if let Some((link, stages)) = &group.bridge {
                let part = inline_part(plan, link, Some((!vertical, indices[1] > indices[0])))?;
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
                let (_, (mut before, mut after)) = part_size(&part, !vertical);
                if reverse(side) {
                    std::mem::swap(&mut before, &mut after);
                }
                let distance = base + prefix + before + 4.0;
                branches.push(Branch {
                    part,
                    lanes: [indices[0], indices[1]],
                    distance,
                });
                Some((stages, distance + after + 4.0))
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
                    base,
                    boundary.map(|(stages, end)| (stages[i], end)),
                    vertical,
                    font,
                );
                depth = depth.max(lane.depth(vertical, font));
                lanes[index] = Some(lane);
            }
        }
        let lanes: Vec<_> = lanes.into_iter().map(Option::unwrap).collect();
        let mut gaps: Vec<_> = lanes
            .windows(2)
            .map(|pair| spacing.max(pair[0].extents.1 + pair[1].extents.0 + 4.0))
            .collect();
        for branch in &branches {
            let [mut first, mut last] = branch.lanes;
            if first > last {
                std::mem::swap(&mut first, &mut last);
            }
            let minimum = part_size(&branch.part, !vertical).0;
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
                    before.max(4.0 - position + lane.extents.0),
                    after.max(position + lane.extents.1 + 4.0 - span * scale),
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
            let mut cursor = offset + 20.0;
            page.line((frame.x + x, frame.y + y), point(cursor, row), color, 1.05);
            for (part, &center) in lane.parts.iter().zip(&lane.centers) {
                let half = part_size(part, vertical).0 / 2.0;
                let (near, far) = (offset + center - half, offset + center + half);
                page.line(point(cursor, row), point(near, row), color, 1.05);
                draw_part(page, part, point(near, row), point(far, row), color)?;
                cursor = far;
            }
            let end = offset + lane.end;
            page.line(point(cursor, row), point(end, row), color, 1.05);
            if !lane.name.is_empty() {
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
            draw_part(page, &branch.part, start, end, color)?;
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
    color: &str,
) -> Result<()> {
    let Asset::Symbol(svg) = &part.template.asset else {
        bail!("引线组元件缺少符号")
    };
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
    let (x, y) = (
        center_x - (a * mid + c * part.near.y) * COMPONENT_SCALE,
        center_y - (b * mid + d * part.near.y) * COMPONENT_SCALE,
    );
    let anchor = |pin: &Anchor| {
        (
            x + (a * pin.x + c * pin.y) * COMPONENT_SCALE,
            y + (b * pin.x + d * pin.y) * COMPONENT_SCALE,
        )
    };
    page.line(start, anchor(part.near), color, 1.05);
    page.line(anchor(part.far), end, color, 1.05);
    write!(
        page.0,
        r#"<g transform="translate({x} {y}) scale({COMPONENT_SCALE}) matrix({a} {b} {c} {d} 0 0)" font-family="{FONT_NAME}">{svg}</g>"#
    )?;
    let caption = &part.caption;
    if vertical {
        let right = x + (a * w + c * h).max(0.0) * COMPONENT_SCALE;
        if caption.has_rotation() {
            caption.draw(
                page,
                (right + 5.0, center_y - caption.height() / 2.0),
                MUTED,
            );
        } else {
            page.text(
                (
                    right + 5.0,
                    center_y + center_to_baseline(&caption.text, COMPONENT_FONT),
                ),
                &caption.text,
                COMPONENT_FONT,
                MUTED,
                Align::Start,
            );
        }
    } else {
        let bottom = y + (b * w + d * h).max(0.0) * COMPONENT_SCALE;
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
