use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::library::{self, Photo, SymbolLayout, Template};

#[derive(Deserialize)]
struct Project {
    version: u32,
    title: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    colors: HashMap<String, String>,
    sheets: Vec<Sheet>,
    instances: Vec<Device>,
    nets: Vec<Net>,
    #[serde(default)]
    lead_groups: Vec<GroupSpec>,
    #[serde(default, deserialize_with = "present")]
    text_rotation: Option<TextRotation>,
    #[serde(default, deserialize_with = "present")]
    net_label_rotation: Option<TextRotation>,
    #[serde(default, deserialize_with = "present")]
    net_label_style: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    module_style: Option<Value>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    value: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(value).map(Some)
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum TextRotation {
    Horizontal,
    Follow,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LabelShape {
    Text,
    Rect,
    RoundedRect,
    Pill,
}

#[derive(Clone, Default)]
pub struct LabelStyle {
    pub shape: Option<LabelShape>,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub text_color: Option<String>,
    pub stroke_width: Option<f32>,
    pub radius: Option<f32>,
    pub padding_x: Option<f32>,
    pub padding_y: Option<f32>,
}

impl LabelStyle {
    fn read(value: Option<Value>, context: &str) -> Result<Self> {
        fn take<T: serde::de::DeserializeOwned>(
            fields: &mut Map<String, Value>,
            context: &str,
            field: &str,
        ) -> Result<Option<T>> {
            fields
                .remove(field)
                .map(serde_json::from_value)
                .transpose()
                .with_context(|| format!("{context}.{field} 配置无效"))
        }

        let Some(value) = value else {
            return Ok(Self::default());
        };
        let Value::Object(mut fields) = value else {
            anyhow::bail!("{context} 应为对象");
        };
        let style = Self {
            shape: take(&mut fields, context, "shape")?,
            fill: take(&mut fields, context, "fill")?,
            stroke: take(&mut fields, context, "stroke")?,
            text_color: take(&mut fields, context, "text_color")?,
            stroke_width: take(&mut fields, context, "stroke_width")?,
            radius: take(&mut fields, context, "radius")?,
            padding_x: take(&mut fields, context, "padding_x")?,
            padding_y: take(&mut fields, context, "padding_y")?,
        };
        if let Some(field) = fields.keys().next() {
            anyhow::bail!("{context} 不支持字段 {field}");
        }
        style.validate(context)?;
        Ok(style)
    }

    fn validate(&self, context: &str) -> Result<()> {
        for (field, color, transparent) in [
            ("fill", &self.fill, true),
            ("stroke", &self.stroke, true),
            ("text_color", &self.text_color, false),
        ] {
            if let Some(color) = color {
                ensure!(
                    (transparent && color == "none")
                        || (color.len() == 7
                            && color.starts_with('#')
                            && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)),
                    "{context}.{field} 应使用 #RRGGBB{}",
                    if transparent { " 或 none" } else { "" }
                );
            }
        }
        for (field, value) in [
            ("stroke_width", self.stroke_width),
            ("radius", self.radius),
            ("padding_x", self.padding_x),
            ("padding_y", self.padding_y),
        ] {
            ensure!(
                value.is_none_or(|value| value.is_finite() && value >= 0.0),
                "{context}.{field} 应为有限非负数"
            );
        }
        Ok(())
    }

    fn with_defaults(self, defaults: &Self) -> Self {
        Self {
            shape: self.shape.or(defaults.shape),
            fill: self.fill.or_else(|| defaults.fill.clone()),
            stroke: self.stroke.or_else(|| defaults.stroke.clone()),
            text_color: self.text_color.or_else(|| defaults.text_color.clone()),
            stroke_width: self.stroke_width.or(defaults.stroke_width),
            radius: self.radius.or(defaults.radius),
            padding_x: self.padding_x.or(defaults.padding_x),
            padding_y: self.padding_y.or(defaults.padding_y),
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModuleShape {
    Template,
    Rect,
    RoundedRect,
}

#[derive(Clone, Default)]
pub struct ModuleStyle {
    pub shape: Option<ModuleShape>,
    pub body: LabelStyle,
    pub title: LabelStyle,
}

impl ModuleStyle {
    fn read(value: Option<Value>, context: &str) -> Result<Self> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        let Value::Object(mut fields) = value else {
            anyhow::bail!("{context} 应为对象");
        };
        let shape = fields
            .remove("shape")
            .map(serde_json::from_value)
            .transpose()
            .with_context(|| format!("{context}.shape 应为 template、rect 或 rounded_rect"))?;
        let title = LabelStyle::read(fields.remove("title"), &format!("{context}.title"))?;
        for field in fields.keys() {
            ensure!(
                matches!(
                    field.as_str(),
                    "fill" | "stroke" | "stroke_width" | "radius"
                ),
                "{context} 不支持字段 {field}"
            );
        }
        let body = LabelStyle::read(Some(Value::Object(fields)), context)?;
        Ok(Self { shape, body, title })
    }

    fn with_defaults(self, defaults: &Self) -> Self {
        Self {
            shape: self.shape.or(defaults.shape),
            body: self.body.with_defaults(&defaults.body),
            title: self.title.with_defaults(&defaults.title),
        }
    }

    pub fn has_body(&self) -> bool {
        matches!(
            self.shape,
            Some(ModuleShape::Rect | ModuleShape::RoundedRect)
        ) || self.body.fill.is_some()
            || self.body.stroke.is_some()
            || self.body.stroke_width.is_some()
            || self.body.radius.is_some()
    }
}

#[derive(Deserialize)]
struct GroupSpec {
    leads: Vec<LeadSpec>,
    bridge: Option<String>,
}

#[derive(Deserialize)]
struct LeadSpec {
    from: String,
    #[serde(default)]
    series: Vec<String>,
}

#[derive(Deserialize)]
pub struct Sheet {
    pub id: String,
    pub title: String,
    pub photo: Option<SheetPhoto>,
}

#[derive(Deserialize)]
pub struct SheetPhoto {
    pub file: String,
    pub caption: String,
    pub marks: Vec<Value>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub reference: String,
    pub sheet: String,
    #[serde(default)]
    pub segments: Vec<Segment>,
    pub template: String,
    pub view: Option<String>,
    pub parameters: Option<Value>,
    pub layout: Option<SymbolLayout>,
    #[serde(default)]
    pub rotation: u16,
    #[serde(default, deserialize_with = "present")]
    pub note_rotation: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    pub reference_rotation: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    pub name_rotation: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    text_rotation: Option<TextRotation>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub station: Option<String>,
    pub inline_at: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub component_scale: Option<f32>,
    #[serde(default, deserialize_with = "present")]
    pub module_scale: Option<f32>,
    #[serde(rename = "module_style", default, deserialize_with = "present")]
    module_style_spec: Option<Value>,
    #[serde(skip)]
    pub module_style: ModuleStyle,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub sheet: String,
    pub start: u64,
    pub end: u64,
}

impl Device {
    pub fn text_angles(&self, artwork_angle: u16) -> [u16; 3] {
        let base = if self.text_rotation == Some(TextRotation::Follow) {
            artwork_angle % 180
        } else {
            0
        };
        [
            self.reference_rotation,
            self.name_rotation,
            self.note_rotation,
        ]
        .map(|angle| angle.unwrap_or(base))
    }
}

#[derive(Deserialize)]
struct Net {
    name: String,
    members: Vec<String>,
    #[serde(default)]
    external: bool,
    #[serde(default, deserialize_with = "present")]
    label_rotation: Option<TextRotation>,
    #[serde(default, deserialize_with = "present")]
    label_style: Option<Value>,
}

pub struct InlineLink {
    pub device: usize,
    pub near: usize,
    pub far: usize,
}

pub struct GroupRun {
    pub pin: String,
    pub parts: Vec<InlineLink>,
    pub end: String,
}

pub struct LeadGroup {
    pub runs: Vec<GroupRun>,
    pub bridge: Option<(InlineLink, [usize; 2])>,
}

pub struct Plan {
    pub title: String,
    pub source: String,
    pub internal: String,
    pub external: String,
    pub sheets: Vec<Sheet>,
    pub devices: Vec<(Device, Template)>,
    pub members: HashMap<String, String>,
    pub following_net_labels: HashSet<String>,
    pub net_label_styles: HashMap<String, LabelStyle>,
    pub inline: HashMap<String, InlineLink>,
    pub lead_groups: HashMap<String, Vec<LeadGroup>>,
    pub grouped_devices: HashSet<usize>,
    pub endpoint_names: HashMap<String, String>,
    pub nets: Map<String, Value>,
    root: std::path::PathBuf,
}

impl Plan {
    pub fn photo(&self, filename: &str) -> Result<Photo> {
        let path = self
            .root
            .join(filename)
            .canonicalize()
            .with_context(|| format!("无法读取工程实物照片 {filename}"))?;
        ensure!(
            path.starts_with(&self.root) && path.is_file(),
            "资源应是工程内的文件 {filename}"
        );
        Photo::from_bytes(&fs::read(path)?)
    }
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

fn printable(value: &str) -> bool {
    !value.is_empty() && value == value.trim() && value.chars().all(|char| !char.is_control())
}

pub fn load(path: &Path) -> Result<Plan> {
    let project: Project = serde_json::from_slice(
        &fs::read(path).with_context(|| format!("无法读取工程 {}", path.display()))?,
    )
    .with_context(|| format!("工程 JSON 无效 {}", path.display()))?;
    ensure!(matches!(project.version, 1 | 2), "工程版本应为 1 或 2");
    ensure!(
        project.version == 2 || project.lead_groups.is_empty(),
        "lead_groups 需要工程版本 2"
    );
    ensure!(
        !project.sheets.is_empty() && !project.instances.is_empty(),
        "工程至少需要一页和一个配件实例"
    );
    for (role, color) in &project.colors {
        ensure!(
            matches!(role.as_str(), "internal" | "external"),
            "工程 colors 仅支持 internal 或 external"
        );
        ensure!(
            color.len() == 7
                && color.starts_with('#')
                && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
            "工程 colors.{role} 应使用 #RRGGBB 格式"
        );
    }
    let color = |role| {
        project
            .colors
            .get(role)
            .map(String::as_str)
            .unwrap_or("#1c5c94")
            .to_owned()
    };
    let internal = color("internal");
    let external = color("external");
    let mut sheets = HashSet::new();
    for sheet in &project.sheets {
        ensure!(
            token(&sheet.id) && sheets.insert(sheet.id.clone()),
            "图页 {:?} 标识无效或重复",
            sheet.id
        );
    }
    let mut devices = Vec::new();
    let mut identifiers = HashSet::new();
    let mut references = HashSet::new();
    let mut endpoint_names = HashMap::new();
    let mut legacy_endpoints = HashMap::new();
    ensure!(
        project.version == 2 || project.text_rotation.is_none(),
        "text_rotation 需要工程版本 2"
    );
    ensure!(
        project.version == 2 || project.module_style.is_none(),
        "module_style 需要工程版本 2"
    );
    let module_defaults = ModuleStyle::read(project.module_style, "工程 module_style")?;
    for mut device in project.instances {
        ensure!(
            token(&device.id) && identifiers.insert(device.id.clone()),
            "配件实例 {:?} 标识无效或重复",
            device.id
        );
        ensure!(
            token(&device.reference) && references.insert(device.reference.clone()),
            "位号 {:?} 标识无效或重复",
            device.reference
        );
        ensure!(
            sheets.contains(&device.sheet),
            "{} 引用了不存在的图页",
            device.reference
        );
        ensure!(
            project.version == 2 || device.layout.is_none(),
            "layout 需要工程版本 2"
        );
        ensure!(
            project.version == 2 || device.text_rotation.is_none(),
            "text_rotation 需要工程版本 2"
        );
        device.text_rotation = device.text_rotation.or(project.text_rotation);
        for (field, angle) in [
            ("rotation", device.rotation),
            (
                "reference_rotation",
                device.reference_rotation.unwrap_or_default(),
            ),
            ("name_rotation", device.name_rotation.unwrap_or_default()),
            ("note_rotation", device.note_rotation.unwrap_or_default()),
        ] {
            ensure!(
                matches!(angle, 0 | 90 | 180 | 270),
                "{} 的 {field} 应为 0、90、180 或 270",
                device.reference
            );
            ensure!(project.version == 2 || angle == 0, "{field} 需要工程版本 2");
        }
        ensure!(
            device.rotation == 0 || device.inline_at.is_none(),
            "inline_at 元件的方向由引线决定"
        );
        for (field, scale) in [
            ("component_scale", device.component_scale),
            ("module_scale", device.module_scale),
        ] {
            if let Some(scale) = scale {
                ensure!(
                    project.version == 2,
                    "{} 的 {field} 需要工程版本 2",
                    device.reference
                );
                ensure!(
                    scale.is_finite() && scale > 0.0,
                    "{} 的 {field} 应为有限正数",
                    device.reference
                );
            }
        }
        ensure!(
            project.version == 2 || device.module_style_spec.is_none(),
            "{} 的 module_style 需要工程版本 2",
            device.reference
        );
        let custom_title = device
            .module_style_spec
            .as_ref()
            .and_then(|value| value.get("title"))
            .and_then(Value::as_object)
            .is_some_and(|fields| !fields.is_empty());
        device.module_style = ModuleStyle::read(
            device.module_style_spec.take(),
            &format!("{} 的 module_style", device.reference),
        )?
        .with_defaults(&module_defaults);
        let mut template = library::load_with_layout(
            &device.template,
            device.view.as_deref(),
            device.parameters.as_ref(),
            &internal,
            device.layout.as_ref(),
            &[],
        )?;
        ensure!(
            !custom_title || template.component_anchors().is_none(),
            "{} 的 module_style.title 仅适用于有独立标题的模块",
            device.reference
        );
        if !device.segments.is_empty() {
            ensure!(
                project.version == 2 && template.public["id"] == "中盛继电器模块",
                "{} 的 segments 仅支持版本 2 的中盛继电器模块",
                device.reference
            );
            ensure!(
                device.inline_at.is_none() && device.layout.is_none(),
                "{} 的分段不支持 inline_at 或 layout",
                device.reference
            );
            let params = device.parameters.as_ref();
            ensure!(
                params.and_then(|p| p.get("channel_start")).is_none()
                    && params.and_then(|p| p.get("channel_end")).is_none(),
                "segments 不能与通道范围参数同时使用"
            );
            let inputs = params
                .and_then(|p| p.get("inputs"))
                .and_then(Value::as_u64)
                .unwrap_or(16);
            let outputs = params
                .and_then(|p| p.get("outputs"))
                .and_then(Value::as_u64)
                .unwrap_or(16);
            let total = inputs.max(outputs);
            let mut covered = HashSet::new();
            let mut segment_sheets = HashSet::new();
            ensure!(
                device.segments[0].sheet == device.sheet,
                "首个分段图页应与设备图页一致"
            );
            for segment in &device.segments {
                ensure!(
                    sheets.contains(&segment.sheet) && segment_sheets.insert(&segment.sheet),
                    "分段图页不存在或重复"
                );
                ensure!(
                    segment.start >= 1 && segment.start <= segment.end && segment.end <= total,
                    "分段通道范围无效"
                );
                for channel in segment.start..=segment.end {
                    ensure!(covered.insert(channel), "分段通道重复");
                }
            }
            ensure!(covered.len() as u64 == total, "分段必须覆盖全部通道");
        }
        template.apply_module_style(&device.module_style)?;
        ensure!(
            template.public["model_locked"] != true || device.note.is_empty(),
            "{} 的通道小字由模板参数生成，请移除 note 并设置 parameters",
            device.reference
        );
        if let Some(station) = &device.station {
            ensure!(printable(station), "{} 的站号应为文本", device.reference);
            ensure!(
                template.public["fields"].get("station").is_some(),
                "{} 的模板不支持站号",
                device.reference
            );
        }
        for anchor in &template.anchors {
            let key = format!("{}.{}", device.id, anchor.pin);
            let name = format!("{}.{}", device.reference, anchor.pin);
            if template.public["id"] == "中盛继电器模块" {
                for (earlier, current) in [("V+", "DC+"), ("V-", "DC-")] {
                    if anchor.pin == current
                        && !template.anchors.iter().any(|anchor| anchor.pin == earlier)
                    {
                        let previous = format!("{}.{earlier}", device.id);
                        endpoint_names.insert(previous.clone(), name.clone());
                        legacy_endpoints.insert(previous, key.clone());
                    }
                }
            }
            endpoint_names.insert(key, name);
        }
        devices.push((device, template));
    }

    let mut nets = Map::new();
    let mut members = HashMap::new();
    let mut internal_pairs = HashSet::new();
    let mut external_nets = HashSet::new();
    let mut following_net_labels = HashSet::new();
    let mut net_label_styles = HashMap::new();
    ensure!(
        project.version == 2 || project.net_label_rotation.is_none(),
        "net_label_rotation 需要工程版本 2"
    );
    ensure!(
        project.version == 2 || project.net_label_style.is_none(),
        "net_label_style 需要工程版本 2"
    );
    let label_defaults = LabelStyle::read(project.net_label_style, "工程 net_label_style")?;
    let mut display_names = HashMap::new();
    for net in project.nets {
        ensure!(
            printable(&net.name) && !nets.contains_key(&net.name),
            "网络 {:?} 标识无效或重复",
            net.name
        );
        // Warn about visually similar names without changing the electrical identity.
        let normalized = net.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(previous) = display_names.insert(normalized, net.name.clone()) {
            eprintln!(
                "接线图警告：网名 {previous:?} 和 {:?} 仅空格不同，请核对标识",
                net.name
            );
        }
        ensure!(
            project.version == 2 || net.label_rotation.is_none(),
            "网络 {} 的 label_rotation 需要工程版本 2",
            net.name
        );
        if net.label_rotation.or(project.net_label_rotation) == Some(TextRotation::Follow) {
            following_net_labels.insert(net.name.clone());
        }
        ensure!(
            project.version == 2 || net.label_style.is_none(),
            "网络 {} 的 label_style 需要工程版本 2",
            net.name
        );
        let style = LabelStyle::read(
            net.label_style,
            &format!("网络 {} 的 label_style", net.name),
        )?;
        net_label_styles.insert(net.name.clone(), style.with_defaults(&label_defaults));
        let minimum = if net.external { 1 } else { 2 };
        ensure!(
            net.members.len() >= minimum,
            "网络 {} 至少需要 {minimum} 个端子",
            net.name
        );
        let mut endpoints = Vec::new();
        for endpoint in &net.members {
            let canonical = legacy_endpoints.get(endpoint).unwrap_or(endpoint);
            let name = endpoint_names
                .get(canonical)
                .with_context(|| format!("端子不存在或已加入网络 {endpoint}"))?;
            ensure!(
                members
                    .insert(canonical.clone(), net.name.clone())
                    .is_none(),
                "端子不存在或已加入网络 {endpoint}"
            );
            endpoints.push(name);
        }
        if !net.external && endpoints.len() == 2 {
            internal_pairs.insert(net.name.clone());
        }
        if net.external {
            external_nets.insert(net.name.clone());
        }
        nets.insert(net.name, json!(endpoints));
    }
    let hosts: HashMap<_, _> = devices
        .iter()
        .map(|(device, _)| (device.id.as_str(), device))
        .collect();
    let mut inline = HashMap::new();
    for (index, (device, template)) in devices.iter().enumerate() {
        let Some(target) = &device.inline_at else {
            continue;
        };
        let target = legacy_endpoints.get(target).unwrap_or(target);
        let reference = &device.reference;
        let (host_id, _) = target
            .split_once('.')
            .with_context(|| format!("{reference} 的 inline_at 应填写 实例ID.端子ID"))?;
        ensure!(
            host_id != device.id && endpoint_names.contains_key(target),
            "{reference} 的组合端子不存在 {target:?}"
        );
        let host = hosts[host_id];
        ensure!(
            device.sheet == host.sheet && host.inline_at.is_none(),
            "{reference} 应接到同页独立绘制的配件端子 {target}"
        );
        let pins = template
            .component_anchors()
            .with_context(|| format!("{reference} 的组合绘制需要左右同高的两端符号"))?;
        let near = members
            .get(target)
            .filter(|net| internal_pairs.contains(*net))
            .and_then(|net| {
                pins.into_iter().find(|pin| {
                    let key = format!("{}.{}", device.id, template.anchors[*pin].pin);
                    members.get(&key) == Some(net)
                })
            })
            .with_context(|| format!("{reference} 和 {target} 应通过只含这两个端子的网络连接"))?;
        let far = if near == pins[0] { pins[1] } else { pins[0] };
        inline.insert(
            target.clone(),
            InlineLink {
                device: index,
                near,
                far,
            },
        );
    }
    let mut plan = Plan {
        title: project.title,
        source: project.source,
        internal,
        external,
        sheets: project.sheets,
        devices,
        members,
        following_net_labels,
        net_label_styles,
        inline,
        lead_groups: HashMap::new(),
        grouped_devices: HashSet::new(),
        endpoint_names,
        nets,
        root: path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?,
    };
    load_lead_groups(
        &mut plan,
        project.lead_groups,
        &legacy_endpoints,
        &external_nets,
    )?;
    for (index, (device, _)) in plan.devices.iter().enumerate() {
        let mounted = device.inline_at.is_some() || plan.grouped_devices.contains(&index);
        ensure!(
            device.component_scale.is_none() || mounted,
            "{} 的 component_scale 仅适用于串联或跨接元件",
            device.reference
        );
        ensure!(
            device.module_scale.is_none() || !mounted,
            "{} 的 module_scale 仅适用于独立绘制的实例",
            device.reference
        );
    }
    if plan.external != plan.internal {
        for &index in &plan.grouped_devices {
            let (device, template) = &mut plan.devices[index];
            *template = library::load_with_layout(
                &device.template,
                device.view.as_deref(),
                device.parameters.as_ref(),
                &plan.external,
                device.layout.as_ref(),
                &[],
            )?;
        }
    }
    for (index, (device, _)) in plan.devices.iter().enumerate() {
        if !device.segments.is_empty() {
            ensure!(
                !plan.grouped_devices.contains(&index)
                    && !plan.lead_groups.contains_key(&device.id)
                    && !plan
                        .inline
                        .keys()
                        .any(|key| key.starts_with(&format!("{}.", device.id))),
                "分段模块暂不支持组合元件或引线组"
            );
        }
    }
    Ok(plan)
}

fn load_lead_groups(
    plan: &mut Plan,
    specs: Vec<GroupSpec>,
    aliases: &HashMap<String, String>,
    external: &HashSet<String>,
) -> Result<()> {
    let ids: HashMap<_, _> = plan
        .devices
        .iter()
        .enumerate()
        .map(|(i, (device, _))| (device.id.as_str(), i))
        .collect();
    let mut claimed = HashSet::new();
    for (index, spec) in specs.into_iter().enumerate() {
        let context = format!("引线组 {}", index + 1);
        ensure!(
            (1..=2).contains(&spec.leads.len()),
            "{context} 需要一到两根引线"
        );
        ensure!(
            spec.bridge.is_none() || spec.leads.len() == 2,
            "{context} 的 bridge 需要两根引线"
        );
        let host_endpoint = aliases
            .get(&spec.leads[0].from)
            .unwrap_or(&spec.leads[0].from);
        let (host_id, _) = host_endpoint
            .split_once('.')
            .with_context(|| format!("{context} 的 from 应填写 实例ID.端子ID"))?;
        let host_index = *ids
            .get(host_id)
            .with_context(|| format!("{context} 需要有效的模块实例"))?;
        let (host, template) = &plan.devices[host_index];
        ensure!(host.inline_at.is_none(), "{context} 需要独立的模块实例");

        let mut resolve_part = |id: &str| -> Result<(usize, [usize; 2])> {
            let index = *ids
                .get(id)
                .with_context(|| format!("{context} 的元件 {id} 不存在"))?;
            let (device, template) = &plan.devices[index];
            ensure!(
                index != host_index && device.sheet == host.sheet && device.inline_at.is_none(),
                "{context} 的元件 {id} 应为同页未配置 inline_at 的实例"
            );
            ensure!(
                device.rotation == 0,
                "{context} 的元件 {id} 的方向由引线决定"
            );
            ensure!(
                plan.grouped_devices.insert(index),
                "{context} 的元件 {id} 已在引线组中"
            );
            let pins = template
                .component_anchors()
                .with_context(|| format!("{context} 的元件 {id} 需要左右同高的两端符号"))?;
            Ok((index, pins))
        };
        let port_net = |id: &str, pin: usize| {
            let anchor = &plan.devices[ids[id]].1.anchors[pin];
            plan.members.get(&format!("{id}.{}", anchor.pin))
        };
        let mut runs = Vec::new();
        let mut run_nets = Vec::new();
        let mut local_nets = HashSet::new();
        let mut side = None;
        for lead in &spec.leads {
            let endpoint = aliases.get(&lead.from).unwrap_or(&lead.from);
            let (id, pin) = endpoint
                .split_once('.')
                .with_context(|| format!("{context} 的 from 应填写 实例ID.端子ID"))?;
            ensure!(id == host_id, "{context} 的管脚应属于同一模块");
            let anchor = template
                .anchors
                .iter()
                .find(|anchor| anchor.pin == pin)
                .with_context(|| format!("{context} 的管脚 {endpoint} 不存在"))?;
            ensure!(
                side.replace(anchor.side)
                    .is_none_or(|last| last == anchor.side),
                "{context} 的管脚应在模块同一侧"
            );
            ensure!(
                claimed.insert(endpoint.clone()) && !plan.inline.contains_key(endpoint),
                "{context} 的管脚 {endpoint} 已用于组合绘制"
            );
            let mut name = plan
                .members
                .get(endpoint)
                .with_context(|| format!("{context} 的管脚 {endpoint} 未加入网络"))?;
            let mut nodes = vec![name];
            let mut parts = Vec::new();
            for id in &lead.series {
                let (device, pins) = resolve_part(id)?;
                let [mut near, mut far] = pins;
                if port_net(id, near) != Some(name) {
                    std::mem::swap(&mut near, &mut far);
                }
                ensure!(
                    port_net(id, near) == Some(name),
                    "{context} 中 {id} 未接到网络 {name}"
                );
                name = port_net(id, far)
                    .with_context(|| format!("{context} 中 {id} 的另一端未加入网络"))?;
                parts.push(InlineLink { device, near, far });
                nodes.push(name);
            }
            ensure!(
                nodes.iter().all(|&name| local_nets.insert(name)),
                "{context} 的引线各段应使用不同网络"
            );
            runs.push(GroupRun {
                pin: pin.to_owned(),
                parts,
                end: name.clone(),
            });
            run_nets.push(nodes);
        }
        ensure!(
            spec.bridge.is_some() || runs.iter().any(|run| !run.parts.is_empty()),
            "{context} 缺少元件"
        );
        let bridge = if let Some(id) = &spec.bridge {
            let (device, pins) = resolve_part(id)?;
            let position = |lane: usize| {
                pins.iter().find_map(|&pin| {
                    let name = port_net(id, pin)?;
                    run_nets[lane]
                        .iter()
                        .position(|&net| net == name)
                        .map(|stage| (pin, stage))
                })
            };
            let ((near, a), (far, b)) = position(0)
                .zip(position(1))
                .with_context(|| format!("{context} 中 {id} 两端应分别连接两根引线"))?;
            Some((InlineLink { device, near, far }, [a, b]))
        } else {
            None
        };
        for (lane, nodes) in run_nets.iter().enumerate() {
            for (stage, &name) in nodes[..nodes.len() - 1].iter().enumerate() {
                let expected = if bridge
                    .as_ref()
                    .is_some_and(|(_, stages)| stages[lane] == stage)
                {
                    3
                } else {
                    2
                };
                ensure!(
                    !external.contains(name)
                        && plan.nets[name].as_array().unwrap().len() == expected,
                    "{context} 的内部网络 {name} 含未绘制的连接"
                );
            }
        }
        plan.lead_groups
            .entry(host_id.to_owned())
            .or_default()
            .push(LeadGroup { runs, bridge });
    }
    for &index in &plan.grouped_devices {
        let id = &plan.devices[index].0.id;
        ensure!(
            !plan.lead_groups.contains_key(id)
                && !plan
                    .inline
                    .keys()
                    .any(|target| target.split_once('.').is_some_and(|(host, _)| host == id)),
            "引线组里的元件 {id} 不能同时作为模块引出其他组合"
        );
    }
    Ok(())
}

#[cfg(test)]
mod segment_tests {
    use super::*;

    #[test]
    fn relay_segments_use_the_same_interface_visibility_as_the_netlist() -> Result<()> {
        let mut project = json!({
            "version": 2,
            "title": "继电器接口显示",
            "sheets": [
                {"id": "P01", "title": "第一段"},
                {"id": "P02", "title": "第二段"}
            ],
            "instances": [{
                "id": "relay", "reference": "RB1", "template": "中盛继电器模块@1", "sheet": "P01",
                "parameters": {"inputs": 4, "outputs": 4, "show_interfaces": false},
                "segments": [
                    {"sheet": "P01", "start": 1, "end": 2},
                    {"sheet": "P02", "start": 3, "end": 4}
                ]
            }],
            "nets": []
        });
        let temporary = tempfile::tempdir()?;
        let path = temporary.path().join("project.json");
        let pins = ["DC+", "DC-", "A/H", "B/L", "COM"];
        for show_interfaces in [false, true] {
            project["instances"][0]["parameters"]["show_interfaces"] = json!(show_interfaces);
            fs::write(&path, serde_json::to_vec(&project)?)?;
            let plan = load(&path)?;
            for pin in pins {
                assert_eq!(
                    plan.endpoint_names.contains_key(&format!("relay.{pin}")),
                    show_interfaces
                );
            }
            let pages = crate::drawing::compose(&plan)?;
            let outputs =
                crate::drawing::write_svg(&pages, &temporary.path().join("output.svg"), &path)?;
            assert_eq!(outputs.len(), 2);
            for (index, output) in outputs.iter().enumerate() {
                let svg = xmltree::Element::parse(fs::File::open(output)?)?;
                let desc = svg
                    .get_child("desc")
                    .and_then(xmltree::Element::get_text)
                    .context("图纸缺少描述")?;
                for pin in pins {
                    assert_eq!(
                        desc.lines().any(|line| line == pin),
                        show_interfaces && index == 0,
                        "{pin} 页 {}",
                        index + 1
                    );
                }
            }
        }
        project["instances"][0]["parameters"]["show_interfaces"] = json!(false);
        project["nets"] = json!([{"name": "供电", "external": true, "members": ["relay.DC+"]}]);
        fs::write(&path, serde_json::to_vec(&project)?)?;
        assert!(load(&path).is_err());
        Ok(())
    }

    #[test]
    fn relay_segments_render_and_reject_overlaps_and_gaps() -> Result<()> {
        let example = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../projects/中盛继电器64路/project-64.json");
        let mut value: Value = serde_json::from_slice(&fs::read(example)?)?;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("project.json");
        let save = |value: &Value| -> Result<()> {
            fs::write(&path, serde_json::to_vec(value)?)?;
            Ok(())
        };
        save(&value)?;
        let plan = load(&path)?;
        let pages = crate::drawing::compose(&plan)?;
        assert_eq!(pages.len(), 4);
        let outputs = crate::drawing::write_svg(&pages, &temp.path().join("output.svg"), &path)?;
        for (index, output) in outputs.iter().enumerate() {
            let svg = fs::read_to_string(output)?;
            let root = xmltree::Element::parse(svg.as_bytes())?;
            let desc = root
                .get_child("desc")
                .context("图纸缺少描述")?
                .get_text()
                .context("图纸描述为空")?;
            for pin in ["A/H", "B/L", "DC+", "DC-"] {
                assert_eq!(
                    desc.lines().any(|line| line == pin),
                    index == 0,
                    "{pin} 页 {}",
                    index + 1
                );
            }
        }
        assert_eq!(plan.nets.len(), 64);
        value["instances"][0]["segments"][1]["start"] = json!(16);
        save(&value)?;
        assert!(load(&path).is_err());
        value["instances"][0]["segments"][1]["start"] = json!(18);
        save(&value)?;
        assert!(load(&path).is_err());
        Ok(())
    }
}
