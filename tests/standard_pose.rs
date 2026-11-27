//! Checks the **standard pose** (`docs/design/rigs.md`): every humanoid is built like KayKit's
//! characters, so one set of animation clips and rules moves them all.
//!
//! **Skinned models** (`RigTemplate::Skinned`: every humanoid the game shows, animated by
//! KayKit's clips), and every model in `assets/models/kaykit/`: KayKit's `Rig_Medium` skeleton
//! (its 23 bones, named and nested as KayKit's), in its rest pose (a T-pose, facing +Z, feet on
//! the ground, left = +X), the hand sockets on the `handslot` bones, skinned meshes, and every
//! clip the model's `ClipSetDef` names is in the file.
//!
//! **Rigid `Biped` models** (the procedural fallback for a humanoid that can't use clips; none
//! today) — for every registered one it reads the .glb and checks:
//! - the six parts exist, and `Head`, the arms and the legs are children of `Body`;
//! - the parts aren't rotated (the rest pose is modelled, not rotated into place);
//! - the arms stick out sideways (the T-pose): the left one along +X, the right one along -X;
//! - hand sockets, if any, are inside their arm near its far end;
//! - the joints are where a body's joints are: neck above shoulders above hips above the
//!   ground, left and right mirrored (left = +X, the character's own left when facing +Z);
//! - the legs reach the ground and the feet point forward (+Z).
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
    /// Local rotation (relative to its parent).
    rotation: Quat,
    /// Bounding box of its mesh in its own space (min, max), if it has a mesh.
    bounds: Option<(Vec3, Vec3)>,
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

/// Reads the node tree of a .glb (only the JSON chunk is needed: glTF stores each mesh's
/// position bounds in its accessors). The JSON is read with `ron`, which understands it.
fn read_nodes(path: &Path) -> Vec<Node> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&bytes[0..4], b"glTF", "{} is not a .glb", path.display());
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json = std::str::from_utf8(&bytes[20..20 + json_len]).unwrap();
    let doc: Value = ron::from_str(json).expect("glTF JSON parses");

    let accessors = get(&doc, "accessors").map_or(&[][..], seq);
    let meshes = get(&doc, "meshes").map_or(&[][..], seq);
    let mesh_bounds = |index: usize| -> Option<(Vec3, Vec3)> {
        let mut bounds: Option<(Vec3, Vec3)> = None;
        for primitive in seq(get(&meshes[index], "primitives")?) {
            let accessor =
                &accessors[number(get(get(primitive, "attributes")?, "POSITION")?) as usize];
            let lo = Vec3::from_slice(&floats(get(accessor, "min"))?);
            let hi = Vec3::from_slice(&floats(get(accessor, "max"))?);
            bounds = Some(bounds.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        }
        bounds
    };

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
                rotation,
                bounds: get(node, "mesh").and_then(|m| mesh_bounds(number(m) as usize)),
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

/// What's wrong with one model (empty if it follows the standard pose).
fn problems(path: &Path) -> Vec<String> {
    let nodes = read_nodes(path);
    let by_name: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.name.as_str(), i))
        .collect();
    let mut problems = Vec::new();

    let required = RigTemplate::Biped.required_parts();
    let missing: Vec<_> = required
        .iter()
        .filter(|p| !by_name.contains_key(*p))
        .collect();
    if !missing.is_empty() {
        return vec![format!("missing parts {missing:?}")];
    }
    let node = |name: &str| &nodes[by_name[name]];
    let pivot = |name: &str| node(name).world.w_axis.truncate();

    // Hierarchy and rotations.
    for name in required {
        if *name != part::BODY && node(name).parent != Some(by_name[part::BODY]) {
            problems.push(format!("{name} should be a child of Body"));
        }
        if node(name).rotation.angle_between(Quat::IDENTITY) > 1f32.to_radians() {
            problems.push(format!(
                "{name} is rotated; model the pose, keep rotations at zero"
            ));
        }
    }

    // World-space bounding box of a part (its rotation is identity, so min/max just move).
    let world_bounds = |name: &str| -> Option<(Vec3, Vec3)> {
        let n = node(name);
        let (lo, hi) = n.bounds?;
        let (a, b) = (n.world.transform_point3(lo), n.world.transform_point3(hi));
        Some((a.min(b), b.max(a)))
    };
    let mut height = 0.0f32;
    for n in &nodes {
        if let Some((lo, hi)) = n.bounds {
            for corner in [lo, hi] {
                height = height.max(n.world.transform_point3(corner).y);
            }
        }
    }
    let tolerance = 0.05 * height;

    // Arms: out to the sides (T-pose).
    for (arm, side, socket) in [
        (part::ARM_LEFT, 1.0f32, part::HAND_LEFT_SOCKET),
        (part::ARM_RIGHT, -1.0, part::HAND_RIGHT_SOCKET),
    ] {
        let Some((lo, hi)) = world_bounds(arm) else {
            problems.push(format!("{arm} has no mesh"));
            continue;
        };
        let shoulder = pivot(arm);
        let out = if side > 0.0 {
            hi.x - shoulder.x
        } else {
            shoulder.x - lo.x
        };
        let inward = if side > 0.0 {
            shoulder.x - lo.x
        } else {
            hi.x - shoulder.x
        };
        let down = shoulder.y - lo.y;
        if out < 2.0 * down.max(inward) {
            problems.push(format!(
                "{arm} doesn't stick out sideways: reaches {out:.2} m out, {down:.2} m down, \
                 {inward:.2} m in (T-pose: arms along {}X)",
                if side > 0.0 { "+" } else { "-" }
            ));
        }
        if let Some(&s) = by_name.get(socket) {
            let hand = nodes[s].world.w_axis.truncate();
            let mut ancestor = nodes[s].parent;
            while ancestor.is_some_and(|a| a != by_name[arm]) {
                ancestor = ancestor.and_then(|a| nodes[a].parent);
            }
            if ancestor.is_none() {
                problems.push(format!("{socket} should be inside {arm}"));
            }
            if side * (hand.x - shoulder.x) < 0.5 * out || (hand.y - shoulder.y).abs() > 0.5 * out {
                problems.push(format!("{socket} isn't near the end of {arm}"));
            }
        }
    }

    // Joints: neck above shoulders above hips above the ground; left and right mirrored.
    let (neck, left_shoulder, right_shoulder) = (
        pivot(part::HEAD),
        pivot(part::ARM_LEFT),
        pivot(part::ARM_RIGHT),
    );
    let (left_hip, right_hip) = (pivot(part::LEG_LEFT), pivot(part::LEG_RIGHT));
    if neck.y <= left_shoulder.y.max(right_shoulder.y) - tolerance {
        problems.push("the neck (Head's origin) should be above the shoulders".into());
    }
    if left_shoulder.y.min(right_shoulder.y) <= left_hip.y.max(right_hip.y) {
        problems.push("the shoulders should be above the hips".into());
    }
    if !(left_hip.y > 0.0 && right_hip.y > 0.0) {
        problems.push("the hips should be above the feet".into());
    }
    for (what, left, right) in [
        ("shoulders", left_shoulder, right_shoulder),
        ("hips", left_hip, right_hip),
    ] {
        if !(left.x > 0.0 && right.x < 0.0) {
            problems.push(format!("left {what} should be at +X, right at -X"));
        }
        if (left.x + right.x).abs() > tolerance || (left.y - right.y).abs() > tolerance {
            problems.push(format!("the {what} aren't mirrored"));
        }
    }

    // Legs: down to the ground, feet forward.
    for leg in [part::LEG_LEFT, part::LEG_RIGHT] {
        let Some((lo, hi)) = world_bounds(leg) else {
            problems.push(format!("{leg} has no mesh"));
            continue;
        };
        if lo.y.abs() > tolerance {
            problems.push(format!(
                "{leg} should reach the ground (lowest point {:.2} m)",
                lo.y
            ));
        }
        let hip = pivot(leg);
        if hi.z - hip.z < hip.z - lo.z {
            problems.push(format!("{leg}: the foot should point forward (+Z)"));
        }
    }
    problems
}

/// The files to check: registered `Biped` models, and everything converted from KayKit
/// except skinned models (`RigTemplate::Skinned`, animated by clips: they keep KayKit's
/// skeleton instead of rigid parts).
fn biped_files() -> BTreeSet<String> {
    let app = content_app();
    let models = app.world().resource::<Registry<ModelDef>>();
    let mut files: BTreeSet<String> = models
        .iter()
        .filter(|m| m.rig == RigTemplate::Biped)
        .filter_map(|m| m.gltf.map(str::to_string))
        .collect();
    let skinned: BTreeSet<String> = models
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
        let file = format!("models/kaykit/{name}");
        if name.ends_with(".glb") && !skinned.contains(&file) {
            files.insert(file);
        }
    }
    files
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

#[test]
fn every_biped_follows_the_standard_pose() {
    // (Empty today: every humanoid is skinned. The check stays for rigid fallbacks.)
    let files = biped_files();
    let mut report = Vec::new();
    for file in &files {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(file);
        for problem in problems(&path) {
            report.push(format!("{file}: {problem}"));
        }
    }
    assert!(
        report.is_empty(),
        "models breaking the standard pose (docs/design/rigs.md):\n{}",
        report.join("\n")
    );
}

/// The check itself catches the old pose: a copy of a model with its arms hanging down.
#[test]
fn hanging_arms_are_caught() {
    let dir = std::env::temp_dir().join("project_x_standard_pose");
    std::fs::create_dir_all(&dir).unwrap();
    // The Phase 1 human (arms down), as it was before KayKit, is in git history only; build a
    // minimal biped .glb by hand instead: six nodes, arms' meshes hanging below the shoulders.
    let path = dir.join("hanging.glb");
    std::fs::write(&path, hanging_arms_glb()).unwrap();
    let found = problems(&path);
    assert!(
        found
            .iter()
            .any(|p| p.contains("ArmLeft doesn't stick out sideways")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|p| p.contains("ArmRight doesn't stick out sideways")),
        "{found:?}"
    );
}

/// A .glb with only a JSON chunk: a biped whose arms hang down (boxes as accessor bounds).
fn hanging_arms_glb() -> Vec<u8> {
    let boxes = [
        ([-0.2, 0.0, -0.15], [0.2, 0.5, 0.15]),    // body
        ([-0.25, 0.0, -0.25], [0.25, 0.5, 0.25]),  // head
        ([-0.05, -0.4, -0.05], [0.05, 0.0, 0.05]), // arms, hanging
        ([-0.06, -0.3, -0.06], [0.06, 0.0, 0.15]), // legs
    ];
    let accessors: Vec<String> = boxes
        .iter()
        .map(|(lo, hi)| {
            format!(
                r#"{{"componentType":5126,"count":8,"type":"VEC3","min":[{},{},{}],"max":[{},{},{}]}}"#,
                lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]
            )
        })
        .collect();
    let meshes: Vec<String> = (0..4)
        .map(|i| format!(r#"{{"primitives":[{{"attributes":{{"POSITION":{i}}}}}]}}"#))
        .collect();
    let nodes = [
        r#"{"name":"Body","mesh":0,"translation":[0,0.3,0],"children":[1,2,3,4,5]}"#,
        r#"{"name":"Head","mesh":1,"translation":[0,0.5,0]}"#,
        r#"{"name":"ArmLeft","mesh":2,"translation":[0.25,0.45,0]}"#,
        r#"{"name":"ArmRight","mesh":2,"translation":[-0.25,0.45,0]}"#,
        r#"{"name":"LegLeft","mesh":3,"translation":[0.1,0.0,0]}"#,
        r#"{"name":"LegRight","mesh":3,"translation":[-0.1,0.0,0]}"#,
    ];
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"accessors":[{}],"meshes":[{}],"nodes":[{}]}}"#,
        accessors.join(","),
        meshes.join(","),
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

// ------------------------------------------------------------------------------------------
// Skinned models
// ------------------------------------------------------------------------------------------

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
