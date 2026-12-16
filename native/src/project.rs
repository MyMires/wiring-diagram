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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub reference: String,
    pub sheet: String,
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
        let template = library::load_with_layout(
            &device.template,
            device.view.as_deref(),
            device.parameters.as_ref(),
            &internal,
            device.layout.as_ref(),
            &[],
        )?;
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
    ensure!(
        project.version == 2 || project.net_label_rotation.is_none(),
        "net_label_rotation 需要工程版本 2"
    );
    for net in project.nets {
        ensure!(
            printable(&net.name) && !nets.contains_key(&net.name),
            "网络 {:?} 标识无效或重复",
            net.name
        );
        ensure!(
            project.version == 2 || net.label_rotation.is_none(),
            "网络 {} 的 label_rotation 需要工程版本 2",
            net.name
        );
        if net.label_rotation.or(project.net_label_rotation) == Some(TextRotation::Follow) {
            following_net_labels.insert(net.name.clone());
        }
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
