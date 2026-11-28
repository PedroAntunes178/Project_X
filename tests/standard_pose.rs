//! Checks the **standard pose** (`docs/design/rigs.md`): every humanoid is built like KayKit's
//! characters, so one set of animation clips and rules moves them all.
//!
//! Every humanoid is a **skinned model** (`RigTemplate::Skinned`, animated by KayKit's clips).
//! For every registered one, and every model in `assets/models/kaykit/`, it reads the .glb and
//! checks: KayKit's `Rig_Medium` skeleton (its 23 bones, named and nested as KayKit's), in its
//! rest pose (a T-pose, facing +Z, feet on the ground, left = +X), the hand sockets on the
//! `handslot` bones, skinned meshes, and every clip the model's `ClipSetDef` names is in the
//! file.
//!
//! If this fails for a new model, the message says which rule; `tools/blender/kaykit_to_rig.py`
//! (KayKit characters) and `tools/blender/repose_biped.py` (our own models) produce the pose.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use bevy::prelude::*;
use project_x::content::BaseContentPlugin;
use project_x::core::CorePlugin;
use project_x::core::models::ModelDef;
use project_x::core::registry::Registry;
use project_x::core::rigs::{ClipSetDef, RigTemplate, part};
use project_x::npcs::NpcsPlugin;
use ron::Value;

/// One node of the glTF scene, in model space.
#[derive(Debug, Clone)]
struct Node {
    name: String,
    parent: Option<usize>,
    /// Model-space transform.
    world: Mat4,
    /// A skinned mesh (bent by bones).
    skinned: bool,
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Map(map) => map.get(&Value::String(key.into())),
        _ => None,
    }
}

fn number(value: &Value) -> f32 {
    match value {
        Value::Number(n) => n.into_f64() as f32,
        _ => panic!("expected a number, got {value:?}"),
    }
}

fn seq(value: &Value) -> &[Value] {
    match value {
        Value::Seq(items) => items,
        _ => panic!("expected an array"),
    }
}

fn floats(value: Option<&Value>) -> Option<Vec<f32>> {
    value.map(|v| seq(v).iter().map(number).collect())
}

/// Reads the node tree of a .glb (only the JSON chunk is needed). The JSON is read with `ron`,
/// which understands it.
fn read_nodes(path: &Path) -> Vec<Node> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&bytes[0..4], b"glTF", "{} is not a .glb", path.display());
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json = std::str::from_utf8(&bytes[20..20 + json_len]).unwrap();
    let doc: Value = ron::from_str(json).expect("glTF JSON parses");

    let raw = seq(get(&doc, "nodes").expect("the file has nodes"));
    let mut nodes: Vec<Node> = raw
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let translation =
                floats(get(node, "translation")).map_or(Vec3::ZERO, |v| Vec3::from_slice(&v));
            let rotation =
                floats(get(node, "rotation")).map_or(Quat::IDENTITY, |v| Quat::from_slice(&v));
            let scale = floats(get(node, "scale")).map_or(Vec3::ONE, |v| Vec3::from_slice(&v));
            Node {
                name: match get(node, "name") {
                    Some(Value::String(name)) => name.clone(),
                    _ => format!("node {i}"),
                },
                parent: None,
                world: Mat4::from_scale_rotation_translation(scale, rotation, translation),
                skinned: get(node, "skin").is_some(),
            }
        })
        .collect();
    for (i, node) in raw.iter().enumerate() {
        for child in get(node, "children").map_or(&[][..], seq) {
            nodes[number(child) as usize].parent = Some(i);
        }
    }
    // Local -> model space, parents first (glTF trees are shallow; just walk up each time).
    let locals: Vec<Mat4> = nodes.iter().map(|n| n.world).collect();
    for i in 0..nodes.len() {
        let mut world = locals[i];
        let mut at = nodes[i].parent;
        while let Some(p) = at {
            world = locals[p] * world;
            at = nodes[p].parent;
        }
        nodes[i].world = world;
    }
    nodes
}

/// Every content definition (the NPCs register their own models).
fn content_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
        NpcsPlugin,
    ));
    app
}

/// KayKit's `Rig_Medium` bones and their parents.
const BONES: [(&str, &str); 23] = [
    ("root", "Rig_Medium"),
    ("hips", "root"),
    ("spine", "hips"),
    ("chest", "spine"),
    ("head", "chest"),
    ("upperarm.l", "chest"),
    ("lowerarm.l", "upperarm.l"),
    ("wrist.l", "lowerarm.l"),
    ("hand.l", "wrist.l"),
    ("handslot.l", "hand.l"),
    ("upperarm.r", "chest"),
    ("lowerarm.r", "upperarm.r"),
    ("wrist.r", "lowerarm.r"),
    ("hand.r", "wrist.r"),
    ("handslot.r", "hand.r"),
    ("upperleg.l", "hips"),
    ("lowerleg.l", "upperleg.l"),
    ("foot.l", "lowerleg.l"),
    ("toes.l", "foot.l"),
    ("upperleg.r", "hips"),
    ("lowerleg.r", "upperleg.r"),
    ("foot.r", "lowerleg.r"),
    ("toes.r", "foot.r"),
];

/// The skinned models to check: registered `Skinned` models and everything in
/// `assets/models/kaykit/` (the conversion script only makes skinned models now).
fn skinned_files() -> BTreeSet<String> {
    let app = content_app();
    let models = app.world().resource::<Registry<ModelDef>>();
    let mut files: BTreeSet<String> = models
        .iter()
        .filter(|m| m.rig == RigTemplate::Skinned)
        .filter_map(|m| m.gltf.map(str::to_string))
        .collect();
    let kaykit = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/models/kaykit");
    for entry in std::fs::read_dir(kaykit)
        .expect("assets/models/kaykit exists")
        .flatten()
    {
        let name = entry.file_name().into_string().unwrap();
        if name.ends_with(".glb") {
            files.insert(format!("models/kaykit/{name}"));
        }
    }
    files
}

/// What's wrong with one skinned model (empty if it has KayKit's skeleton in its rest pose).
fn skinned_problems(path: &Path) -> Vec<String> {
    let nodes = read_nodes(path);
    let by_name: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.name.as_str(), i))
        .collect();
    let mut problems = Vec::new();
    let parent_name = |i: usize| nodes[i].parent.map(|p| nodes[p].name.as_str());
    for (bone, parent) in BONES {
        match by_name.get(bone) {
            None => problems.push(format!("no bone `{bone}`")),
            Some(&i) if parent_name(i) != Some(parent) => problems.push(format!(
                "`{bone}` should hang from `{parent}`, not {:?}",
                parent_name(i)
            )),
            _ => {}
        }
    }
    for (socket, bone) in [
        (part::HAND_LEFT_SOCKET, "handslot.l"),
        (part::HAND_RIGHT_SOCKET, "handslot.r"),
    ] {
        match by_name.get(socket) {
            None => problems.push(format!("no `{socket}`")),
            Some(&i) if parent_name(i) != Some(bone) => {
                problems.push(format!("`{socket}` should hang from `{bone}`"))
            }
            _ => {}
        }
    }
    if !nodes.iter().any(|n| n.skinned) {
        problems.push("no skinned mesh".into());
    }
    if !problems.is_empty() {
        return problems; // the pose checks need every bone
    }

    // Rest pose, in model space.
    let at = |name: &str| nodes[by_name[name]].world.w_axis.truncate();
    let height = at("head").y;
    if !(at("head").y > at("chest").y && at("chest").y > at("hips").y && at("hips").y > 0.0) {
        problems.push("head, chest and hips aren't stacked above the ground".into());
    }
    for (side, sign) in [("l", 1.0_f32), ("r", -1.0)] {
        let (shoulder, hand) = (at(&format!("upperarm.{side}")), at(&format!("handslot.{side}")));
        let arm = hand - shoulder;
        // T-pose: the arm points sideways (left = +X), roughly level.
        if !(arm.x * sign > 0.0 && arm.y.abs() < 0.3 * arm.length()) {
            problems.push(format!("arm .{side} doesn't stick out sideways: {arm}"));
        }
        let (hip, foot, toes) = (
            at(&format!("upperleg.{side}")),
            at(&format!("foot.{side}")),
            at(&format!("toes.{side}")),
        );
        if hip.x * sign <= 0.0 {
            problems.push(format!("leg .{side} is on the wrong side"));
        }
        if foot.y > 0.25 * height {
            problems.push(format!("foot .{side} doesn't reach the ground: {foot}"));
        }
        if toes.z <= foot.z {
            problems.push(format!("toes .{side} don't point forward (+Z)"));
        }
    }
    problems
}

#[test]
fn every_skinned_model_has_kaykits_skeleton() {
    let files = skinned_files();
    for expected in [
        "models/kaykit/wanderer.glb",
        "models/kaykit/greeter.glb",
        "models/golem.glb",
    ] {
        assert!(files.contains(expected), "{expected} is checked: {files:?}");
    }
    let mut report = Vec::new();
    for file in &files {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(file);
        for problem in skinned_problems(&path) {
            report.push(format!("{file}: {problem}"));
        }
    }
    assert!(
        report.is_empty(),
        "skinned models breaking the standard pose (docs/design/rigs.md):\n{}",
        report.join("\n")
    );
}

/// The check itself catches the old pose: a minimal skeleton with its arms hanging down.
#[test]
fn hanging_arms_are_caught() {
    let dir = std::env::temp_dir().join("project_x_standard_pose");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hanging.glb");
    std::fs::write(&path, hanging_arms_glb()).unwrap();
    let found = skinned_problems(&path);
    for side in ["l", "r"] {
        assert!(
            found
                .iter()
                .any(|p| p.contains(&format!("arm .{side} doesn't stick out sideways"))),
            "{found:?}"
        );
    }
    // Only the arms are wrong.
    assert_eq!(found.len(), 2, "{found:?}");
}

/// A .glb with only a JSON chunk: KayKit's bones (no rotations, positions roughly a KayKit
/// character's), the hand sockets and one skinned mesh node, but with the arms hanging down.
fn hanging_arms_glb() -> Vec<u8> {
    // (name, parent, model-space position). The left side is +X; arms hang down (-Y).
    let mut joints: Vec<(String, String, Vec3)> = [
        ("Rig_Medium", "", Vec3::ZERO),
        ("root", "Rig_Medium", Vec3::ZERO),
        ("hips", "root", Vec3::new(0.0, 0.5, 0.0)),
        ("spine", "hips", Vec3::new(0.0, 0.6, 0.0)),
        ("chest", "spine", Vec3::new(0.0, 0.75, 0.0)),
        ("head", "chest", Vec3::new(0.0, 1.0, 0.0)),
        ("HandLeftSocket", "handslot.l", Vec3::new(0.23, 0.4, 0.0)),
        ("HandRightSocket", "handslot.r", Vec3::new(-0.23, 0.4, 0.0)),
    ]
    .map(|(name, parent, at)| (name.to_string(), parent.to_string(), at))
    .into();
    for (side, x) in [("l", 1.0_f32), ("r", -1.0)] {
        let arm = [
            ("upperarm", "chest", Vec3::new(0.2 * x, 0.9, 0.0)),
            ("lowerarm", "upperarm", Vec3::new(0.22 * x, 0.7, 0.0)),
            ("wrist", "lowerarm", Vec3::new(0.23 * x, 0.5, 0.0)),
            ("hand", "wrist", Vec3::new(0.23 * x, 0.45, 0.0)),
            ("handslot", "hand", Vec3::new(0.23 * x, 0.4, 0.0)),
        ];
        let leg = [
            ("upperleg", "hips", Vec3::new(0.1 * x, 0.45, 0.0)),
            ("lowerleg", "upperleg", Vec3::new(0.1 * x, 0.25, 0.0)),
            ("foot", "lowerleg", Vec3::new(0.1 * x, 0.05, 0.0)),
            ("toes", "foot", Vec3::new(0.1 * x, 0.0, 0.1)),
        ];
        for (bone, parent, at) in arm.into_iter().chain(leg) {
            // Bones of a chain hang from the same side's bone; the first from chest or hips.
            let parent = match parent {
                "chest" | "hips" => parent.to_string(),
                _ => format!("{parent}.{side}"),
            };
            joints.push((format!("{bone}.{side}"), parent, at));
        }
    }

    // glTF nodes: local translations (child minus parent) and children by index. The last node
    // is the skinned mesh (`skin` is all the check looks at).
    let index = |name: &str| joints.iter().position(|(n, _, _)| n == name);
    let mut nodes: Vec<String> = joints
        .iter()
        .map(|(name, parent, at)| {
            let local = *at - index(parent).map_or(Vec3::ZERO, |p| joints[p].2);
            let children: Vec<String> = joints
                .iter()
                .enumerate()
                .filter(|(_, (_, p, _))| p == name)
                .map(|(i, _)| i.to_string())
                .collect();
            format!(
                r#"{{"name":"{name}","translation":[{},{},{}],"children":[{}]}}"#,
                local.x,
                local.y,
                local.z,
                children.join(",")
            )
        })
        .collect();
    nodes.push(r#"{"name":"Body","skin":0}"#.into());
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"nodes":[{}]}}"#,
        nodes.join(",")
    )
    .into_bytes();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let mut glb = Vec::new();
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&((12 + 8 + json.len()) as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb
}

/// Names of the animations (clips) in a .glb.
fn clip_names(path: &Path) -> BTreeSet<String> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json = std::str::from_utf8(&bytes[20..20 + json_len]).unwrap();
    let doc: Value = ron::from_str(json).expect("glTF JSON parses");
    get(&doc, "animations")
        .map_or(&[][..], seq)
        .iter()
        .filter_map(|a| match get(a, "name") {
            Some(Value::String(name)) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn every_clip_set_is_valid_and_in_its_model() {
    let app = content_app();
    let models = app.world().resource::<Registry<ModelDef>>();
    let sets = app.world().resource::<Registry<ClipSetDef>>();
    assert!(sets.len() >= 10, "the Wanderer, 5 NPCs and 4 monsters have clips");
    let mut report = Vec::new();
    for set in sets.iter() {
        if let Err(e) = set.clips.validate() {
            report.push(format!("{}: {e}", set.model));
        }
        let Some(model) = models.get(set.model) else {
            report.push(format!("{}: no such model", set.model));
            continue;
        };
        if model.rig != RigTemplate::Skinned {
            report.push(format!("{}: clips for a model that isn't skinned", set.model));
        }
        let Some(file) = model.gltf else {
            report.push(format!("{}: no glTF file", set.model));
            continue;
        };
        let have = clip_names(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join(file));
        for name in set.clips.names() {
            if !have.contains(name) {
                report.push(format!("{file}: no clip `{name}` (used by {})", set.model));
            }
        }
    }
    // Every skinned model has clips.
    for model in models.iter().filter(|m| m.rig == RigTemplate::Skinned) {
        if !sets.contains(model.id) {
            report.push(format!("{}: skinned but no ClipSetDef", model.id));
        }
    }
    assert!(report.is_empty(), "clip problems:\n{}", report.join("\n"));
}
