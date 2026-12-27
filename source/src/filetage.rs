//! Filetage FDM modifié: Filetages FDM's thread on a round face, and on a hollow part a
//! partition behind it, so the wall left at the thread's root is as thick as asked. The
//! thread's settings are kept in the document for Couvercle fileté.

use serde_json::{Value, json};

use crate::geom::{Cylinder, TABLE, V, add, coaxial, cross, cylinders, dot, mm, number_text, round3, scale, sub, unit, vec3};
use crate::{PluginError, fresh_name, invalid, run, thread_with};

/// How far the partition reaches into the part's wall, so the join always shares volume with it.
const BITE: f64 = 0.05;
/// Where the threads made here are kept, keyed by body.
pub const METADATA_KEY: &str = "io.filetage-fdm-modifie.filetages";

/// The other face of the wall the thread is cut into, measured along the threaded face's axis.
struct Behind {
    radius: f64,
    lo: f64,
    hi: f64,
}

struct Target {
    body: String,
    face: Cylinder,
    lo: f64,
    hi: f64,
    external: bool,
    behind: Option<Behind>,
    /// The free end is at `hi`.
    up: bool,
}

struct Settings {
    pas: Option<f64>,
    jeu: f64,
    hand: String,
    /// `libre` = free end, `haut` / `bas` = higher / lower end in world Z.
    cote: String,
    longueur: f64,
    cloison: bool,
    epaisseur: f64,
}

struct Partition {
    added: f64,
    polygon: Vec<[f64; 2]>,
}

pub(crate) fn span(reference: &Cylinder, face: &Cylinder) -> (f64, f64) {
    let t = dot(sub(face.centroid, reference.origin), reference.axis);
    (t - face.length / 2.0, t + face.length / 2.0)
}

fn off_surface(face: &Cylinder, point: V) -> f64 {
    let off = sub(point, face.origin);
    let radial = sub(off, scale(face.axis, dot(off, face.axis)));
    (dot(radial, radial).sqrt() - face.radius).abs()
}

pub(crate) fn by_radius(a: &&Cylinder, b: &&Cylinder) -> std::cmp::Ordering {
    a.radius.partial_cmp(&b.radius).unwrap_or(std::cmp::Ordering::Equal)
}

/// The body or face picked in the dialog's `corps`, else the one selected in the design.
pub(crate) fn picked(params: &Value, design: &Value) -> Option<Value> {
    let usable = |item: &&Value| matches!(item.get("type").and_then(|v| v.as_str()), Some("face" | "body"));
    params
        .get("corps")
        .and_then(|v| v.as_array())
        .and_then(|items| items.iter().find(usable).cloned())
        .or_else(|| design.get("selection").and_then(|v| v.as_array()).and_then(|items| items.iter().find(usable).cloned()))
}

pub(crate) fn body_of(item: &Value) -> String {
    let whole = item.get("type").and_then(|v| v.as_str()) == Some("body");
    item.get("body")
        .or_else(|| if whole { item.get("name") } else { None })
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// On a whole body: its outside for a male thread, its bore for a female one.
fn face_of_body(faces: &[Cylinder], internal: bool) -> Option<usize> {
    let (outer_at, outer) = faces.iter().enumerate().max_by(|(_, a), (_, b)| by_radius(a, b))?;
    if !internal {
        return Some(outer_at);
    }
    faces
        .iter()
        .enumerate()
        .filter(|(_, face)| face.radius < outer.radius - 0.2 && coaxial(outer, face))
        .max_by(|(_, a), (_, b)| by_radius(a, b))
        .map(|(at, _)| at)
}

/// How far the body reaches along an axis.
pub(crate) fn body_extent(body: &str, origin: V, axis: V) -> Result<(f64, f64), PluginError> {
    let raw = run("model.faces", json!({"body": body}))?;
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    for item in raw.get("faces").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(centroid) = vec3(item.get("centroid")) else { continue };
        let t = dot(sub(centroid, origin), axis);
        let half = match (item.pointer("/cylinder/radius").and_then(|v| v.as_f64()), item.get("area").and_then(|v| v.as_f64())) {
            (Some(radius), Some(area)) => area / (std::f64::consts::TAU * radius) / 2.0,
            _ => 0.0,
        };
        lo = lo.min(t - half);
        hi = hi.max(t + half);
    }
    Ok((lo, hi))
}

fn target(params: &Value, design: &Value) -> Result<Option<Target>, PluginError> {
    let Some(item) = picked(params, design) else {
        return Ok(None);
    };
    let whole = item.get("type").and_then(|v| v.as_str()) == Some("body");
    let body = body_of(&item);
    let asked_type = params.get("type").and_then(|v| v.as_str()).unwrap_or("auto");
    let mut faces = cylinders(&body)?;
    if faces.is_empty() {
        return Err(invalid("corps", format!("{body} n'a pas de face ronde à fileter")));
    }
    let index = item.get("index").and_then(|v| v.as_u64());
    let point = vec3(item.get("point"));
    let chosen = if whole {
        Some(face_of_body(&faces, asked_type == "internal").ok_or_else(|| invalid("type", format!("{body} n'a pas de trou à fileter")))?)
    } else {
        faces.iter().position(|face| Some(face.index) == index)
    };
    let chosen = chosen
        .or_else(|| {
            let point = point?;
            faces
                .iter()
                .enumerate()
                .filter(|(_, face)| off_surface(face, point) < 0.05)
                .min_by(|(_, a), (_, b)| off_surface(a, point).partial_cmp(&off_surface(b, point)).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(at, _)| at)
        })
        .ok_or_else(|| invalid("corps", "choisis le corps à fileter, ou une de ses faces rondes"))?;
    let face = faces.swap_remove(chosen);
    let (lo, hi) = span(&face, &face);
    let facing = |other: &&Cylinder| {
        let (a, b) = span(&face, other);
        coaxial(&face, other) && a < hi - 0.1 && b > lo + 0.1
    };
    let outside = faces.iter().filter(facing).filter(|other| other.radius > face.radius + 0.2).min_by(by_radius);
    let inside = faces.iter().filter(facing).filter(|other| other.radius < face.radius - 0.2).max_by(by_radius);
    let external = match asked_type {
        "external" => true,
        "internal" => false,
        _ => outside.is_none(),
    };
    let behind = if external { inside } else { outside }.map(|other| {
        let (lo, hi) = span(&face, other);
        Behind { radius: other.radius, lo, hi }
    });

    // The free end: the one the body does not go past; on a part open at both, the end the
    // other wall's face also reaches (the open end of a pot), else the upper one.
    let (body_lo, body_hi) = body_extent(&body, face.origin, face.axis)?;
    let up = match (body_hi <= hi + 0.05, body_lo >= lo - 0.05) {
        (true, false) => true,
        (false, true) => false,
        _ => {
            let open = behind.as_ref().map(|b| ((b.hi - hi).abs() < 0.05, (b.lo - lo).abs() < 0.05));
            match open {
                Some((true, false)) => true,
                Some((false, true)) => false,
                _ => dot(face.axis, [0.0, 0.0, 1.0]) >= 0.0,
            }
        }
    };
    Ok(Some(Target { body, face, lo, hi, external, behind, up }))
}

fn settings(params: &Value) -> Result<Settings, PluginError> {
    let number = |key: &str, default: f64| params.get(key).and_then(|v| v.as_f64()).unwrap_or(default);
    let pas = match params.get("pas").and_then(|v| v.as_str()).unwrap_or("auto") {
        "auto" | "" => None,
        text => Some(text.parse::<f64>().map_err(|_| invalid("pas", format!("pas illisible : {text}")))?),
    };
    let jeu_text = params.get("jeu").and_then(|v| v.as_str()).unwrap_or("0.100");
    let jeu = jeu_text.parse::<f64>().map_err(|_| invalid("jeu", format!("jeu illisible : {jeu_text}")))?;
    let hand = params.get("hand").and_then(|v| v.as_str()).unwrap_or("right").to_string();
    if hand != "right" && hand != "left" {
        return Err(invalid("hand", "à droite ou à gauche"));
    }
    let cote = params.get("cote").and_then(|v| v.as_str()).unwrap_or("libre").to_string();
    if !matches!(cote.as_str(), "libre" | "haut" | "bas") {
        return Err(invalid("cote", "bout libre, en haut ou en bas"));
    }
    let set = Settings {
        pas,
        jeu,
        hand,
        cote,
        longueur: number("longueur", 0.0),
        cloison: params.get("cloison").and_then(|v| v.as_bool()).unwrap_or(true),
        epaisseur: number("cloison_epaisseur", 1.6),
    };
    if !(0.0..=500.0).contains(&set.longueur) {
        return Err(invalid("longueur", "entre 0 et 500 mm"));
    }
    if !(0.4..=20.0).contains(&set.epaisseur) {
        return Err(invalid("cloison_epaisseur", "entre 0,4 et 20 mm"));
    }
    Ok(set)
}

/// Apply the dialog's haut / bas / libre choice onto the detected free end.
fn apply_cote(target: &mut Target, cote: &str) {
    match cote {
        "haut" | "bas" => {
            let at = |t: f64| add(target.face.origin, scale(target.face.axis, t));
            let hi_is_haut = at(target.hi)[2] >= at(target.lo)[2];
            target.up = if cote == "haut" { hi_is_haut } else { !hi_is_haut };
        }
        _ => {}
    }
}

/// The finest pitch of the FDM table for this diameter, when it is a table diameter.
fn finest(diameter: f64) -> Option<f64> {
    TABLE.iter().find(|(d, _)| (d - diameter).abs() < 0.05).map(|(_, pitches)| pitches[0])
}

fn pitch_for(target: &Target, set: &Settings) -> Option<f64> {
    set.pas.or_else(|| finest(2.0 * target.face.radius))
}

/// The threaded length: as asked, else the whole face.
fn threaded_length(target: &Target, set: &Settings) -> f64 {
    let whole = target.hi - target.lo;
    if set.longueur > 0.0 { set.longueur.min(whole) } else { whole }
}

/// The threaded stretch along the axis, at the chosen end (`target.up` → `hi`).
fn zone(target: &Target, length: f64) -> (f64, f64) {
    if target.up { (target.hi - length, target.hi) } else { (target.lo, target.lo + length) }
}

/// Filetages FDM's root radius: the minor diameter of a male thread, the major of a female one.
fn root_estimate(target: &Target, pitch: f64, jeu: f64) -> f64 {
    if target.external { target.face.radius - jeu - pitch / 4.0 } else { target.face.radius + jeu }
}

fn wall_left(target: &Target, behind: &Behind, root: f64) -> f64 {
    if target.external { root - behind.radius } else { behind.radius - root }
}

fn partition(target: &Target, (lo, hi): (f64, f64), root: f64, thickness: f64) -> Result<Option<Partition>, PluginError> {
    let Some(behind) = target.behind.as_ref() else {
        return Ok(None);
    };
    let lo = lo.max(behind.lo);
    let hi = hi.min(behind.hi);
    if hi - lo < 0.2 || wall_left(target, behind, root) >= thickness - 1e-3 {
        return Ok(None);
    }
    let (need, side) = if target.external { (root - thickness, 1.0) } else { (root + thickness, -1.0) };
    if need < 0.5 {
        return Err(invalid("cloison_epaisseur", format!("le filet ne laisse pas la place d'une cloison de {} mm", mm(thickness))));
    }
    let added = (behind.radius - need).abs();
    // Each end goes on to the wall's end when that is near, else slopes back at 45° to print without support.
    let (lo_wall, lo_need) = if lo - behind.lo <= added + 1e-6 { (behind.lo, behind.lo) } else { (lo - added, lo) };
    let (hi_wall, hi_need) = if behind.hi - hi <= added + 1e-6 { (behind.hi, behind.hi) } else { (hi + added, hi) };
    let edge = behind.radius + side * BITE;
    let mut polygon = vec![[edge, lo_wall], [edge, hi_wall]];
    if hi_wall != hi_need {
        polygon.push([behind.radius, hi_wall]);
    }
    polygon.push([need, hi_need]);
    polygon.push([need, lo_need]);
    if lo_wall != lo_need {
        polygon.push([behind.radius, lo_wall]);
    }
    Ok(Some(Partition { added, polygon }))
}

pub fn hints(params: &Value, design: &Value) -> Result<Value, PluginError> {
    let Some(mut target) = target(params, design)? else {
        return Ok(json!({"type": {"hint": "Choisis le corps à fileter (ou une de ses faces rondes)."}}));
    };
    let set = settings(params)?;
    apply_cote(&mut target, &set.cote);
    let kind = if target.external { "mâle" } else { "femelle" };
    let diameter = mm(2.0 * target.face.radius);
    let length = threaded_length(&target, &set);
    let side = match set.cote.as_str() {
        "haut" => "en haut",
        "bas" => "en bas",
        _ => "au bout libre",
    };
    let Some(pitch) = pitch_for(&target, &set) else {
        let text = format!("Filet {kind} Ø{diameter}, pas habituel de Filetages FDM, {side}. La cloison est calculée après le filetage.");
        return Ok(json!({"type": {"hint": text}}));
    };
    let mut text = format!("Filet {kind} Ø{diameter}, pas {}, sur {} mm {side}.", number_text(pitch), mm(length));
    let root = root_estimate(&target, pitch, set.jeu);
    match target.behind.as_ref() {
        None => text.push_str(" Pièce pleine derrière le filet : pas de cloison à ajouter."),
        Some(behind) => {
            text.push_str(&format!(" Paroi au fond du filet : {} mm.", mm(wall_left(&target, behind, root))));
            if !set.cloison {
                text.push_str(" Sans cloison.");
            } else {
                match partition(&target, zone(&target, length), root, set.epaisseur)? {
                    Some(p) => text.push_str(&format!(
                        " Cloison de {} mm ajoutée {}, pour {} mm au fond du filet.",
                        mm(p.added),
                        if target.external { "dans le creux" } else { "autour" },
                        mm(set.epaisseur)
                    )),
                    None => text.push_str(" Assez épaisse : pas de cloison à ajouter."),
                }
            }
        }
    }
    Ok(json!({"type": {"hint": text}}))
}

pub(crate) fn across(u: V) -> V {
    if u[2].abs() > 0.9 { unit(cross(u, [1.0, 0.0, 0.0])) } else { unit(cross(u, [0.0, 0.0, 1.0])) }
}

pub(crate) fn feature_of(reply: &Value) -> Option<u64> {
    reply.get("feature").and_then(|v| v.as_u64())
}

/// A profile of (radius, position along the axis) turned about the axis into `body`.
pub(crate) fn revolve_profile(o: V, u: V, body: &str, polygon: &[[f64; 2]], operation: &str, sketch_name: &str, name: &str) -> Result<Vec<u64>, PluginError> {
    let sketch_name = fresh_name(sketch_name, &inspect_now()?, "sketches")?;
    let sketch = run("sketch.create", json!({"name": sketch_name, "plane": {"origin": o, "x_dir": across(u), "y_dir": u}}))?;
    let sketch_id = sketch.get("sketch").cloned().unwrap_or(json!(sketch_name));
    run("sketch.line", json!({"sketch": sketch_id, "points": polygon, "closed": true}))?;
    run("sketch.finish", json!({}))?;
    let revolved = run(
        "solid.revolve",
        json!({"sketch": sketch_id, "axis": {"origin": o, "dir": u}, "operation": operation, "targets": [body], "name": name}),
    )?;
    Ok([sketch.get("sketch"), revolved.get("feature")].into_iter().flatten().filter_map(|v| v.as_u64()).collect())
}

fn build_partition(target: &Target, partition: &Partition) -> Result<Vec<u64>, PluginError> {
    revolve_profile(target.face.origin, target.face.axis, &target.body, &partition.polygon, "join", "Cloison du filet", "Cloison derrière le filet")
}

/// The preview's stand-in for a thread: rings of its pitch and depth where the helix will be.
pub(crate) fn preview_grooves(o: V, u: V, body: &str, (lo, hi): (f64, f64), surface: f64, outward: bool, pitch: f64) -> Result<(), PluginError> {
    if hi - lo < pitch || surface < 1.5 {
        return Ok(());
    }
    let side = if outward { 1.0 } else { -1.0 };
    let air = surface - side * 0.2;
    let tip = surface + side * pitch / 4.0;
    let mut polygon = vec![[surface - side, lo]];
    let mut t = lo;
    while t + pitch <= hi + 1e-6 {
        polygon.extend([[air, t], [air, t + pitch / 2.0], [tip, t + 0.75 * pitch]]);
        t += pitch;
    }
    polygon.extend([[air, t], [surface - side, t]]);
    revolve_profile(o, u, body, &polygon, "cut", "Aperçu du filet", "Aperçu du filet")?;
    Ok(())
}

pub(crate) fn result_of(reply: &Value) -> Value {
    match reply.get("result") {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

fn folder_ids() -> Result<Vec<u64>, PluginError> {
    let design = run("document.inspect", json!({"timeline": "summary", "bodies": false, "measure": false}))?;
    Ok(design
        .get("timeline_folders")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|folder| folder.get("id").and_then(|v| v.as_u64()))
        .collect())
}

/// Filetages FDM on one face; its result, its whole reply, and the timeline folder it made.
pub(crate) fn thread(kind: &str, pitch: &str, jeu: f64, hand: &str, shank: Option<f64>, face: &Value) -> Result<(Value, Value, Option<u64>), PluginError> {
    thread_at(kind, "auto", pitch, jeu, hand, shank, face)
}

/// Like `thread`, with an explicit FDM diameter (e.g. when the lid plugin shrinks a male thread).
pub(crate) fn thread_at(
    kind: &str,
    diameter: &str,
    pitch: &str,
    jeu: f64,
    hand: &str,
    shank: Option<f64>,
    face: &Value,
) -> Result<(Value, Value, Option<u64>), PluginError> {
    let before = folder_ids()?;
    let reply = thread_with(kind, diameter, pitch, &format!("{jeu:.3}"), hand, shank, face)?;
    let folder = folder_ids()?.into_iter().filter(|id| !before.contains(id)).max();
    Ok((result_of(&reply), reply, folder))
}

/// Where Filetages FDM left the face smooth, the thread is on the other side: that is the threaded stretch.
fn threaded_zone(target: &mut Target, shank: f64, jeu: f64) -> Result<(f64, f64), PluginError> {
    let smooth = cylinders(&target.body)?.into_iter().find(|face| {
        let (a, b) = span(&target.face, face);
        coaxial(&target.face, face)
            && (face.radius - target.face.radius).abs() <= jeu + 0.05
            && (face.length - shank).abs() < 1.5
            && ((a - target.lo).abs() < 0.05 || (b - target.hi).abs() < 0.05)
    });
    if let Some(smooth) = smooth {
        let (a, b) = span(&target.face, &smooth);
        target.up = (a - target.lo).abs() < 0.05;
        return Ok(if target.up { (b, target.hi) } else { (target.lo, a) });
    }
    Ok(zone(target, target.hi - target.lo - shank))
}

pub(crate) fn inspect_now() -> Result<Value, PluginError> {
    run("document.inspect", json!({"timeline": "summary", "bodies": "names", "measure": false}))
}

pub(crate) fn is_preview() -> Result<bool, PluginError> {
    Ok(run("plugin.preview", json!({}))?.get("preview").and_then(|v| v.as_bool()).unwrap_or(false))
}

/// The dialog's live preview may not run another plugin: rings stand for the thread, and the
/// partition is drawn from the sizes Filetages FDM will give.
fn preview(target: &Target, set: &Settings, pitch: Option<f64>, length: f64) -> Result<String, PluginError> {
    let pitch = pitch.unwrap_or(3.0);
    let root = root_estimate(target, pitch, set.jeu);
    let stretch = zone(target, length);
    preview_grooves(target.face.origin, target.face.axis, &target.body, stretch, target.face.radius, !target.external, pitch)?;
    if set.cloison {
        if let Some(p) = partition(target, stretch, root, set.epaisseur)? {
            build_partition(target, &p)?;
        }
    }
    Ok(json!({"apercu": true}).to_string())
}

/// The design's threads made here, keyed by body.
pub(crate) fn stored() -> Result<serde_json::Map<String, Value>, PluginError> {
    let raw = run("document.inspect", json!({"timeline": false, "bodies": false, "measure": false}))?;
    Ok(raw
        .get("metadata")
        .and_then(|metadata| metadata.get(METADATA_KEY))
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

pub fn filetage(params: &Value, design: &Value) -> Result<String, PluginError> {
    let mut target = target(params, design)?.ok_or_else(|| invalid("corps", "choisis le corps à fileter, ou une de ses faces rondes"))?;
    let set = settings(params)?;
    apply_cote(&mut target, &set.cote);
    let pitch = pitch_for(&target, &set);
    let length = threaded_length(&target, &set);
    if is_preview()? {
        return preview(&target, &set, pitch, length);
    }
    let shank = (target.hi - target.lo - length > 0.5).then(|| target.hi - target.lo - length);
    let pitch_text = pitch.map(number_text).unwrap_or_else(|| "auto".into());
    // Filetages FDM leaves the plain shank at the end farther from the pick when both ends
    // look open or joined. Our sample point on the face can sit in the lower half (z≈11 on
    // MANUEL's pot), so FDM would thread the bottom while our preview already drew the top.
    // Aim the pick at the free end: the farther end becomes the head, the thread the tip.
    let tip = if target.up { target.hi - 0.5 } else { target.lo + 0.5 };
    let tip_point = add(
        add(target.face.origin, scale(target.face.axis, tip)),
        scale(across(target.face.axis), target.face.radius),
    );
    let face_ref = json!({"type": "face", "body": target.body, "index": target.face.index, "point": tip_point});
    let kind = if target.external { "external" } else { "internal" };
    let (result, reply, thread_folder) = thread(kind, &pitch_text, set.jeu, &set.hand, shank, &face_ref)?;
    let number = |key: &str| result.get(key).and_then(|v| v.as_f64());
    let root = if target.external { number("minor_diameter") } else { number("major_diameter") }
        .ok_or_else(|| invalid("corps", "Filetages FDM n'a pas donné le fond du filet"))?
        / 2.0;
    let designation = result.get("designation").and_then(|v| v.as_str()).unwrap_or("FDM90").to_string();
    let nominal = designation
        .strip_prefix("FDM90-")
        .and_then(|rest| rest.split('x').next())
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(2.0 * target.face.radius);
    let pitch_done = number("pitch").or(pitch).unwrap_or(3.0);
    let stretch = match shank {
        Some(shank) => threaded_zone(&mut target, shank, set.jeu)?,
        None => (target.lo, target.hi),
    };

    let mut out = json!({
        "corps": target.body,
        "filetage": format!("{designation} {:.3}", set.jeu),
        "type": if target.external { "mâle" } else { "femelle" },
        "longueur_filetee_mm": round3(stretch.1 - stretch.0),
        "resultat": reply,
    });
    if let Some(behind) = target.behind.as_ref() {
        out["paroi_avant_mm"] = json!(round3(wall_left(&target, behind, root)));
    }
    let mut features = Vec::new();
    if set.cloison {
        if let Some(p) = partition(&target, stretch, root, set.epaisseur)? {
            features.extend(build_partition(&target, &p)?);
            out["cloison_mm"] = json!(round3(p.added));
            out["paroi_mm"] = json!(set.epaisseur);
        }
    }
    // Only tidies the timeline: the part is made whether or not it can.
    let _ = run(
        "timeline.group",
        json!({"name": format!("Filetage FDM modifié {designation}"), "features": features, "groups": thread_folder.into_iter().collect::<Vec<_>>()}),
    );

    let mut threads = stored()?;
    threads.insert(
        target.body.clone(),
        json!({
            "body": target.body,
            "origin": target.face.origin,
            "axis": target.face.axis,
            "lo": round3(stretch.0),
            "hi": round3(stretch.1),
            "up": target.up,
            "external": target.external,
            "nominal": nominal,
            "pitch": pitch_done,
            "clearance": set.jeu,
            "hand": set.hand,
            "runout": if shank.is_some() { pitch_done } else { 0.0 },
        }),
    );
    run("document.metadata.set", json!({"key": METADATA_KEY, "value": threads}))?;
    Ok(out.to_string())
}
