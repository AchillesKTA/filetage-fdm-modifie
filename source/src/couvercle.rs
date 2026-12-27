//! Couvercle fileté: the lid (on a male thread) or the plug (in a female one) for a thread made
//! with Filetage FDM modifié, or with Filetages FDM alone. Its thread is the matching one, of the
//! same diameter, pitch, clearance and hand; the lid is set above the part, screwed in, or laid
//! flat beside it to print.

use serde_json::{Value, json};

use crate::filetage::{
    METADATA_KEY, across, body_extent, body_of, by_radius, feature_of, is_preview, picked, preview_grooves, revolve_profile, span, stored,
    thread_at,
};
use crate::geom::{Cylinder, TABLE, V, add, coaxial, cross, cylinders, dot, mm, number_text, round3, scale, sub, unit, vec3};
use crate::{PluginError, fresh_name, invalid, open_double_fond, run};

/// Room between the part's rim and the lid's ceiling when the lid is fully screwed: small enough
/// that the box feels closed, large enough to print without crushing the rim.
const CEILING_GAP: f64 = 0.2;
/// Below this volume, in mm³, the lid and the part are taken as not overlapping.
const FIT_VOLUME: f64 = 0.5;
/// A size typed within this of the computed one, in mm, is the computed one (it is shown to 0.01 mm).
const FIT_DIAMETER: f64 = 0.01;
/// How far above the part the lid is set when it is not screwed in.
const ABOVE: f64 = 10.0;
/// Extra turn below the recorded thread start when pushing the male in; the lid skirt stops here.
const TURN_MARGIN: f64 = 0.3;

/// A thread on the part, along `axis` from `origin`: threaded over `lo`..`hi`, free end at `hi` when `up`.
struct Thread {
    body: String,
    origin: V,
    axis: V,
    lo: f64,
    hi: f64,
    up: bool,
    external: bool,
    nominal: f64,
    pitch: f64,
    jeu: f64,
    hand: String,
    /// Where the thread stops short of the face, its groove ends abruptly: the lid keeps this clear of it.
    runout: f64,
    source: &'static str,
}

struct Settings {
    /// `rentrer` = keep the part's OD and shrink the male thread; `elargir` = collar the part to the lid OD.
    alignement: String,
    /// How far the bore shrinks when the thread is pushed in: `bas`, `moitie` or `bord`.
    reprise: String,
    emboite: bool,
    a_plat: bool,
    paroi: f64,
    dessus: f64,
    prise: f64,
    hauteur: f64,
    diametre: f64,
    /// Modelling-view opacity of the threaded part (browser.opacity), 10..=100.
    opacite: u32,
    hand: String,
}

fn settings(params: &Value) -> Result<Settings, PluginError> {
    let number = |key: &str, default: f64| params.get(key).and_then(|v| v.as_f64()).unwrap_or(default);
    let flag = |key: &str| params.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let alignement = params.get("alignement").and_then(|v| v.as_str()).unwrap_or("rentrer").to_string();
    if !matches!(alignement.as_str(), "rentrer" | "elargir") {
        return Err(invalid("alignement", "rentrer le filet, ou élargir la pièce"));
    }
    let reprise = params.get("reprise").and_then(|v| v.as_str()).unwrap_or("bas").to_string();
    if !matches!(reprise.as_str(), "bas" | "moitie" | "bord") {
        return Err(invalid("reprise", "jusqu'en bas, jusqu'à la moitié, ou au bord"));
    }
    let opacite = params
        .get("opacite")
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|x| x.round() as u64)))
        .unwrap_or(35) as u32;
    let set = Settings {
        alignement,
        reprise,
        emboite: flag("emboite"),
        a_plat: flag("a_plat"),
        paroi: number("paroi", 1.6),
        dessus: number("dessus", 2.0),
        prise: number("prise", 0.0),
        hauteur: number("hauteur", 0.0),
        diametre: number("diametre", 0.0),
        opacite,
        hand: params.get("hand").and_then(|v| v.as_str()).unwrap_or("right").to_string(),
    };
    for (field, value, low, high) in [("paroi", set.paroi, 0.4, 20.0), ("dessus", set.dessus, 0.6, 20.0), ("prise", set.prise, 0.0, 500.0), ("hauteur", set.hauteur, 0.0, 1000.0), ("diametre", set.diametre, 0.0, 2000.0)] {
        if !(low..=high).contains(&value) {
            return Err(invalid(field, format!("entre {} et {} mm", mm(low), mm(high))));
        }
    }
    if !(10..=100).contains(&set.opacite) {
        return Err(invalid("opacite", "entre 10 et 100 %"));
    }
    if set.hand != "right" && set.hand != "left" {
        return Err(invalid("hand", "à droite ou à gauche"));
    }
    Ok(set)
}

/// Dim the body that already exists (never the new lid) — same idea as double fond.
/// - Exécuter: `browser.opacity` (view only, no look change / no export effect).
/// - Aperçu: preview is a read entry and refuses `browser.opacity`, so a temporary
///   `appearance.assign` on the scratch body stands in (thrown away with the preview).
fn dim_existing_body(body: &str, percent: u32, preview: bool) -> Result<(), PluginError> {
    if preview {
        if percent >= 100 {
            return Ok(());
        }
        run(
            "appearance.assign",
            json!({
                "bodies": [body],
                "color": [170, 170, 175],
                "opacity": (percent as f64) / 100.0,
                "name": "Aperçu corps transparent"
            }),
        )?;
        return Ok(());
    }
    run("browser.opacity", json!({"percent": percent, "bodies": [body]}))?;
    Ok(())
}

/// Widest coaxial cylinder on the part: the non-threaded OD a lid should match.
fn outer_radius(thread: &Thread) -> Result<f64, PluginError> {
    let faces = cylinders(&thread.body)?;
    let reference = faces
        .iter()
        .max_by(by_radius)
        .ok_or_else(|| invalid("corps", format!("{} n'a pas de face ronde", thread.body)))?;
    let wide = faces
        .iter()
        .filter(|face| coaxial(reference, face))
        .map(|face| face.radius)
        .fold(0.0_f64, f64::max);
    Ok(wide.max(thread.nominal / 2.0))
}

/// Largest table diameter that still leaves at least `paroi` behind a lid of radius `outer`.
fn diameter_for_flush(outer: f64, paroi: f64, jeu: f64, prefer_pitch: f64) -> Result<(f64, f64), PluginError> {
    let ideal = 2.0 * (outer - paroi - jeu);
    if ideal < 3.0 {
        return Err(invalid(
            "alignement",
            format!("paroi {} mm trop épaisse pour un couvercle au Ø{} mm de la pièce", mm(paroi), mm(2.0 * outer)),
        ));
    }
    let Some((nominal, pitches)) = TABLE.iter().rev().find(|(d, _)| *d <= ideal + 0.05) else {
        return Err(invalid("alignement", format!("pas de diamètre FDM ≤ {} mm", mm(ideal))));
    };
    let pitch = if pitches.iter().any(|p| (*p - prefer_pitch).abs() < 0.05) {
        prefer_pitch
    } else {
        pitches[0]
    };
    Ok((*nominal, pitch))
}

fn from_record(record: &Value) -> Option<Thread> {
    let number = |key: &str| record.get(key).and_then(|v| v.as_f64());
    Some(Thread {
        body: record.get("body")?.as_str()?.to_string(),
        origin: vec3(record.get("origin"))?,
        axis: unit(vec3(record.get("axis"))?),
        lo: number("lo")?,
        hi: number("hi")?,
        up: record.get("up")?.as_bool()?,
        external: record.get("external")?.as_bool()?,
        nominal: number("nominal")?,
        pitch: number("pitch")?,
        jeu: number("clearance")?,
        hand: record.get("hand").and_then(|v| v.as_str()).unwrap_or("right").to_string(),
        runout: number("runout").unwrap_or(0.0),
        source: "Filetage FDM modifié",
    })
}

/// "FDM90-65x4 0.100e thread": diameter, pitch, clearance, and whether it is male.
fn parse_folder(name: &str) -> Option<(f64, f64, f64, bool)> {
    let rest = name.trim().strip_prefix("FDM90-")?;
    let (diameter, rest) = rest.split_once('x')?;
    let mut words = rest.split_whitespace();
    let pitch: f64 = words.next()?.parse().ok()?;
    let class = words.next()?;
    let external = class.ends_with('e');
    let clearance: f64 = class.trim_end_matches(['e', 'i']).parse().ok()?;
    Some((diameter.parse().ok()?, pitch, clearance, external))
}

/// The cylinder Filetages FDM trims its groove with spans the threaded stretch, 0.02 mm past each end.
fn trim_zone(feature: &Value) -> Option<(V, V, f64, f64)> {
    let definition = feature.get("definition")?;
    if feature.get("type")?.as_str()? != "cylinder" || definition.get("operation")?.as_str()? != "intersect" {
        return None;
    }
    let height: f64 = definition.get("height")?.as_str()?.parse().ok()?;
    Some((vec3(definition.get("base"))?, unit(vec3(definition.get("axis"))?), 0.02, height - 0.02))
}

/// Whether each end of the body is closed by a flat face across the thread, like a pot's bottom.
fn closed_ends(body: &str, origin: V, axis: V, (lo, hi): (f64, f64), radius: f64) -> Result<(bool, bool), PluginError> {
    let raw = run("model.faces", json!({"body": body}))?;
    let disc = std::f64::consts::PI * radius * radius;
    let (mut at_lo, mut at_hi) = (false, false);
    for face in raw.get("faces").and_then(|v| v.as_array()).into_iter().flatten() {
        let (Some(normal), Some(centroid), Some(area)) = (vec3(face.get("plane_normal")), vec3(face.get("centroid")), face.get("area").and_then(|v| v.as_f64())) else {
            continue;
        };
        if (dot(unit(normal), axis).abs() - 1.0).abs() > 1e-6 || area < 0.5 * disc {
            continue;
        }
        let t = dot(sub(centroid, origin), axis);
        at_lo |= (t - lo).abs() < 0.5;
        at_hi |= (t - hi).abs() < 0.5;
    }
    Ok((at_lo, at_hi))
}

/// A thread made with Filetages FDM alone: its timeline folder gives its sizes and where it runs.
fn from_fdm(body: &str, hand: &str) -> Result<Option<Thread>, PluginError> {
    let design = run("document.inspect", json!({"timeline": "summary", "bodies": false, "measure": false}))?;
    let mut found = None;
    for folder in design.get("timeline_folders").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(sizes) = folder.get("name").and_then(|v| v.as_str()).and_then(parse_folder) else { continue };
        let ids: Vec<u64> = folder.get("features").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_u64()).collect();
        let features: Vec<Value> = ids.iter().filter_map(|id| run("timeline.inspect", json!({"feature": id})).ok()).collect();
        let owned = features.iter().any(|raw| raw.pointer("/definition/body").and_then(|v| v.as_str()) == Some(body));
        if owned {
            let (nominal, pitch, jeu, external) = sizes;
            found = Some((nominal, pitch, jeu, external, features.iter().find_map(trim_zone)));
        }
    }
    let Some((nominal, pitch, jeu, external, trim)) = found else {
        return Ok(None);
    };
    let crest = if external { nominal / 2.0 - jeu } else { nominal / 2.0 - pitch / 4.0 + jeu };
    let (origin, axis, mut lo, mut hi) = match trim {
        Some(zone) => zone,
        None => {
            let faces = cylinders(body)?;
            let crests: Vec<_> = faces.iter().filter(|face| (face.radius - crest).abs() < 0.03).collect();
            let Some(first) = crests.first() else {
                return Ok(None);
            };
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for face in crests.iter().filter(|face| coaxial(first, face)) {
                let (a, b) = span(first, face);
                lo = lo.min(a);
                hi = hi.max(b);
            }
            (first.origin, first.axis, lo, hi)
        }
    };
    let (body_lo, body_hi) = body_extent(body, origin, axis)?;
    lo = lo.max(body_lo);
    hi = hi.min(body_hi);
    let (past_hi, past_lo) = (body_hi - hi, lo - body_lo);
    let up = if (past_hi - past_lo).abs() < 2.0 {
        // Threaded end to end: the lid goes on the open end, not on a bottom.
        let (closed_lo, closed_hi) = if external { closed_ends(body, origin, axis, (body_lo, body_hi), crest)? } else { (false, false) };
        if closed_lo != closed_hi {
            closed_lo
        } else if (past_hi - past_lo).abs() < 0.1 {
            dot(axis, [0.0, 0.0, 1.0]) >= 0.0
        } else {
            past_hi < past_lo
        }
    } else {
        past_hi < past_lo
    };
    // The chamfer at the free end is part of the thread's reach.
    if up && past_hi < 2.0 {
        hi = body_hi;
    } else if !up && past_lo < 2.0 {
        lo = body_lo;
    }
    Ok(Some(Thread {
        body: body.to_string(),
        origin,
        axis,
        lo,
        hi,
        up,
        external,
        nominal,
        pitch,
        jeu,
        hand: hand.to_string(),
        runout: pitch,
        source: "Filetages FDM",
    }))
}

fn thread_of(params: &Value, design: &Value, set: &Settings) -> Result<Option<Thread>, PluginError> {
    let Some(item) = picked(params, design) else {
        return Ok(None);
    };
    let body = body_of(&item);
    if let Some(found) = stored()?.get(&body).and_then(from_record) {
        return Ok(Some(found));
    }
    from_fdm(&body, &set.hand)?
        .map(Some)
        .ok_or_else(|| invalid("corps", format!("{body} n'a pas de filetage FDM : filete-le d'abord avec Filetage FDM modifié")))
}

/// Usable male thread length (excludes the runout / incomplete start turn).
fn usable_reach(thread: &Thread) -> f64 {
    (thread.hi - thread.lo - thread.runout).max(0.0)
}

/// How much of the thread the cap covers, from the free end.
/// Default: the whole usable male length — female is not shorter, male does not stick out past it.
fn grip(thread: &Thread, set: &Settings) -> Result<f64, PluginError> {
    let reach = usable_reach(thread);
    let grip = if set.prise > 0.0 { set.prise.min(reach) } else { reach };
    if grip < 3.0 {
        return Err(invalid("prise", "le filet est trop court pour y visser un couvercle"));
    }
    Ok(grip)
}

/// The cap's outer radius: the one asked for, no less than the narrowest that keeps the wall.
fn cap_radius(thread: &Thread, set: &Settings) -> Result<f64, PluginError> {
    let least = least_radius(thread, set)?;
    if set.diametre <= 0.0 {
        return Ok(least);
    }
    if set.diametre < 2.0 * least - FIT_DIAMETER {
        return Err(invalid("diametre", format!("au moins Ø{} mm pour garder {} mm de paroi", mm(2.0 * least), mm(set.paroi))));
    }
    Ok(set.diametre / 2.0)
}

/// Where the cap's own thread bottoms out: the wall behind it is measured from here.
fn thread_root_radius(thread: &Thread) -> f64 {
    thread.nominal / 2.0 + thread.jeu
}

/// The narrowest cap: the lid's wall around its thread, or the plug's head as wide as the part.
fn least_radius(thread: &Thread, set: &Settings) -> Result<f64, PluginError> {
    let around = thread_root_radius(thread) + set.paroi;
    if thread.external {
        return Ok(around);
    }
    let reference = cylinders(&thread.body)?;
    let outside = reference
        .iter()
        .filter(|face| (dot(face.axis, thread.axis).abs() - 1.0).abs() < 1e-6)
        .filter(|face| {
            let off = sub(face.origin, thread.origin);
            let radial = sub(off, scale(thread.axis, dot(off, thread.axis)));
            dot(radial, radial).sqrt() < 0.01
        })
        .max_by(by_radius)
        .map(|face| face.radius)
        .unwrap_or(around);
    Ok(outside.max(around))
}

/// The lid's height, and the room it leaves above the part's rim (0 when the ceiling bears on the rim).
/// A typed height below the minimum is raised (never refused): after « rentrer » the host may still
/// hold a stale auto height from the pre-rethread hints.
fn lid_height(set: &Settings, grip: f64) -> Result<(f64, f64), PluginError> {
    let least = grip + CEILING_GAP + set.dessus;
    let height = if set.hauteur <= 0.0 { least } else { set.hauteur.max(least) };
    Ok((height, height - least))
}

/// The room above the rim: as wide as the part's opening, narrower than its rim so the rim
/// bears on the step left below it, which stops the lid where the ceiling did.
fn room_radius(thread: &Thread) -> Result<f64, PluginError> {
    let root = (thread.nominal - thread.pitch / 2.0 - 2.0 * thread.jeu) / 2.0;
    let opening = cylinders(&thread.body)?
        .iter()
        .filter(|face| face.radius < root - 0.3 && face.length > 1.0)
        .filter(|face| {
            let off = sub(face.origin, thread.origin);
            let radial = sub(off, scale(thread.axis, dot(off, thread.axis)));
            (dot(face.axis, thread.axis).abs() - 1.0).abs() < 1e-6 && dot(radial, radial).sqrt() < 0.01
        })
        .map(|face| face.radius)
        .fold(f64::MAX, f64::min);
    Ok(opening.min(root - 1.0))
}

fn designation(thread: &Thread) -> String {
    format!("FDM90-{}x{} {:.3}", number_text(thread.nominal), number_text(thread.pitch), thread.jeu)
}

/// Collar on the non-threaded stretch so the part's smooth OD matches the lid.
fn widen_part(thread: &Thread, lid_radius: f64, design: &Value) -> Result<Vec<u64>, PluginError> {
    let outer = outer_radius(thread)?;
    if lid_radius <= outer + 0.05 {
        return Ok(Vec::new());
    }
    let (body_lo, body_hi) = body_extent(&thread.body, thread.origin, thread.axis)?;
    let (lo, hi) = if thread.up {
        (body_lo, thread.lo.max(body_lo + 0.5))
    } else {
        (thread.hi.min(body_hi - 0.5), body_hi)
    };
    let height = hi - lo;
    if height < 0.5 {
        return Err(invalid(
            "alignement",
            "trop peu de matière non filetée pour y coller une bague : choisis « rentrer le filet », ou filete moins long",
        ));
    }
    let base = add(thread.origin, scale(thread.axis, lo));
    let joined = run(
        "solid.cylinder",
        json!({
            "diameter": 2.0 * lid_radius,
            "height": height,
            "base": base,
            "axis": thread.axis,
            "operation": "join",
            "targets": [thread.body],
            "name": "Affleurement pièce"
        }),
    )?;
    let _ = design;
    Ok(feature_of(&joined).into_iter().collect())
}

/// Inner coaxial radius behind the male thread (the bore), if the part is hollow.
fn behind_radius(thread: &Thread, outer: f64) -> Result<Option<f64>, PluginError> {
    let faces = cylinders(&thread.body)?;
    let reference = faces
        .iter()
        .find(|face| (face.radius - outer).abs() < 0.2)
        .or_else(|| faces.iter().max_by(by_radius))
        .ok_or_else(|| invalid("corps", format!("{} n'a pas de face ronde", thread.body)))?;
    let inner = faces
        .iter()
        .filter(|face| coaxial(reference, face) && face.radius < outer - 0.2)
        .filter(|face| {
            let (a, b) = span(reference, face);
            a < thread.hi - 0.1 && b > thread.lo + 0.1
        })
        .map(|face| face.radius)
        .fold(None, |best: Option<f64>, r| Some(best.map_or(r, |b| b.max(r))));
    Ok(inner)
}

/// A bore wider than the recessed thread, reaching up to the thread and continuing below it.
struct OpenBore {
    body: String,
    radius: f64,
    low: f64,
    high: f64,
    /// Material of `body` continuing past `low`: a floor the full-depth wall can round into.
    floor: f64,
}

/// Bores that the recessed thread would no longer meet: the box stays wide while the thread moves in.
fn open_bores(thread: &Thread, outer: f64, need_behind: f64) -> Result<Vec<OpenBore>, PluginError> {
    let reference = Cylinder {
        index: 0,
        radius: outer,
        axis: thread.axis,
        origin: thread.origin,
        centroid: thread.origin,
        length: 0.0,
        point: json!(thread.origin),
    };
    let names = listed_names(
        run("document.inspect", json!({"timeline": false, "bodies": "names", "measure": false}))?.get("bodies"),
    );
    let limit = thread.lo - TURN_MARGIN;
    let mut found = Vec::new();
    for body in names {
        let mut radius = 0.0;
        let mut low = f64::MAX;
        let mut high = f64::MIN;
        for face in cylinders(&body)? {
            if !coaxial(&reference, &face) || face.radius <= need_behind + 0.25 || face.radius >= outer - 0.15 {
                continue;
            }
            let (start, end) = span(&reference, &face);
            let top = end.min(limit);
            if top - start < 0.4 || top < limit - 1.0 {
                continue;
            }
            if face.radius > radius - 0.05 {
                if face.radius > radius + 0.05 {
                    low = f64::MAX;
                    high = f64::MIN;
                }
                radius = radius.max(face.radius);
                low = low.min(start);
                high = high.max(top);
            }
        }
        if radius <= need_behind + 0.25 || high - low < 0.4 {
            continue;
        }
        let (body_lo, _) = body_extent(&body, thread.origin, thread.axis)?;
        found.push(OpenBore { body, radius, low, high, floor: (low - body_lo).max(0.0) });
    }
    Ok(found)
}

/// Quarter-circle from the narrow bore back out to the old wall. Radius equals the step, so no flat shelf remains.
fn fillet_out(r_old: f64, t_top: f64, radius: f64) -> Vec<[f64; 2]> {
    let mut arc = Vec::with_capacity(8);
    for i in 1..=8 {
        let angle = std::f64::consts::PI + std::f64::consts::FRAC_PI_2 * (i as f64) / 8.0;
        arc.push([r_old + radius * angle.cos(), t_top + radius * angle.sin()]);
    }
    arc
}

/// Reduce `bore` to `need_behind` and blend back to the old wall with a fillet.
/// `bas` goes to the bottom (fillet into a floor when there is one), `moitie` to half the height, `bord` only at the rim.
fn blend_bore(thread: &Thread, bore: &OpenBore, mode: &str, need_behind: f64, features: &mut Vec<u64>) -> Result<bool, PluginError> {
    let step = bore.radius - need_behind;
    let height = bore.high - bore.low;
    if step < 0.3 || height < 0.4 {
        return Ok(false);
    }
    let bite = bore.radius + 0.2;
    let (land, fillet) = match mode {
        "bas" => (height, 0.0),
        "moitie" => {
            let straight = height * 0.5;
            (straight, step.min(height - straight))
        }
        _ => {
            let land = 0.8_f64.min(height * 0.5);
            (land, step.min(height - land))
        }
    };
    // A fillet shorter than the step would leave the flat shelf it is there to remove.
    let full = mode == "bas" || fillet >= step - 0.05;
    let (label, polygon) = if mode == "bas" && bore.floor > 0.4 && height > step.min(2.0) + 0.4 {
        let round = step.min(2.0);
        let mut polygon = vec![[bite, bore.high], [need_behind, bore.high], [need_behind, bore.low + round]];
        let center_r = need_behind + round;
        let center_t = bore.low + round;
        for i in 1..=8 {
            let angle = std::f64::consts::PI + std::f64::consts::FRAC_PI_2 * (i as f64) / 8.0;
            polygon.push([center_r + round * angle.cos(), center_t + round * angle.sin()]);
        }
        polygon.push([bite, bore.low]);
        ("Congé de la paroi jusqu'en bas", polygon)
    } else if full && fillet >= 0.3 {
        let arc_top = bore.high - land;
        let mut polygon = vec![[bite, bore.high], [need_behind, bore.high], [need_behind, arc_top]];
        polygon.extend(fillet_out(bore.radius, arc_top, fillet));
        polygon.push([bite, arc_top - fillet]);
        let label = if mode == "moitie" { "Paroi jusqu'à la moitié" } else { "Paroi au bord" };
        (label, polygon)
    } else {
        (
            "Paroi jusqu'en bas",
            vec![[bite, bore.high], [need_behind, bore.high], [need_behind, bore.low], [bite, bore.low]],
        )
    };
    features.extend(revolve_profile(thread.origin, thread.axis, &bore.body, &polygon, "join", "Reprise de la paroi", label)?);
    Ok(true)
}

fn close_void(thread: &Thread, set: &Settings, need_behind: f64, outer: f64, features: &mut Vec<u64>) -> Result<bool, PluginError> {
    let mut any = false;
    for bore in open_bores(thread, outer, need_behind)? {
        any |= blend_bore(thread, &bore, &set.reprise, need_behind, features)?;
    }
    Ok(any)
}

/// Turn the male thread down and cut a smaller FDM thread so a lid of the part's OD keeps `paroi`.
/// The bool is true when the inner wall was carried down to the floor of the bore.
fn push_thread_in(thread: &mut Thread, set: &Settings, design: &Value, preview: bool) -> Result<(f64, Vec<u64>, Option<u64>, bool), PluginError> {
    if !thread.external {
        return Err(invalid(
            "alignement",
            "« rentrer le filet » sert à un filet mâle ; pour un femelle, élargis plutôt la tête du bouchon",
        ));
    }
    let outer = outer_radius(thread)?;
    let (nominal, pitch) = diameter_for_flush(outer, set.paroi, thread.jeu, thread.pitch)?;
    let mut features = Vec::new();
    let mut thread_folder = None;
    let mut sunk = false;

    if (nominal - thread.nominal).abs() > 0.05 {
        // Margin only toward the shank: do not grow past the free end (avoids a bump under the lid).
        let lo = thread.lo - TURN_MARGIN;
        let hi = thread.hi;
        let height = hi - lo;
        let base = add(thread.origin, scale(thread.axis, lo));
        // Turn to the class major (nominal − 2×jeu), not the table nominal: an unthreaded
        // Ø60 shank inside a Ø60×3 female (minor ≈ 58.7) is what caused the screwed clash.
        let major = (nominal - 2.0 * thread.jeu).max(nominal * 0.9);
        let shaft_r = major / 2.0;
        let need_behind = (shaft_r - set.paroi).max(0.5);
        let behind = behind_radius(thread, outer)?;
        // Read the wide bores before the fill swallows the upper end of this body's own hole.
        let closing = open_bores(thread, outer, need_behind)?;
        // Fill the bore solid before turning: a hollow wall cut past its bore splits the rim off.
        if let Some(behind) = behind {
            if behind > 0.5 {
                let fill = run(
                    "solid.cylinder",
                    json!({
                        "diameter": 2.0 * behind + 0.2,
                        "height": height,
                        "base": base,
                        "axis": thread.axis,
                        "operation": "join",
                        "targets": [thread.body],
                        "name": "Remplissage pour rentrée"
                    }),
                )?;
                features.extend(feature_of(&fill));
            }
        }
        // The recessed thread is smaller than the bore, so it would stand clear of the box.
        // Bring that bore in — to the bottom, to half, or only at the rim — and fillet back to the old wall.
        for bore in &closing {
            sunk |= blend_bore(thread, bore, &set.reprise, need_behind, &mut features)?;
        }
        let ring = fresh_name("Tour du filet", design, "bodies")?;
        let made = run(
            "solid.cylinder",
            json!({
                "diameter": 2.0 * outer + 6.0,
                "height": height,
                "base": base,
                "axis": thread.axis,
                "body_name": ring,
                "name": "Tour du filet"
            }),
        )?;
        features.extend(feature_of(&made));
        let bore = run(
            "solid.cylinder",
            json!({
                "diameter": major,
                "height": height + 0.4,
                "base": add(base, scale(thread.axis, -0.2)),
                "axis": thread.axis,
                "operation": "cut",
                "targets": [ring],
                "name": "Tour : alésage"
            }),
        )?;
        features.extend(feature_of(&bore));
        let before_bodies: Vec<String> = {
            let raw = run("document.inspect", json!({"timeline": false, "bodies": "names", "measure": false}))?;
            raw.get("bodies")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|b| b.as_str().or_else(|| b.get("name").and_then(|v| v.as_str())).map(str::to_string))
                .collect()
        };
        let cut = run(
            "solid.combine",
            json!({"target": thread.body, "tools": [ring], "operation": "cut", "name": "Rentrée du filet"}),
        )?;
        features.extend(feature_of(&cut));
        // A hollow rim cut through can leave the turned neck as its own body: join it back.
        let after = run("document.inspect", json!({"timeline": false, "bodies": "names", "measure": false}))?;
        let extras: Vec<String> = after
            .get("bodies")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|b| b.as_str().or_else(|| b.get("name").and_then(|v| v.as_str())).map(str::to_string))
            .filter(|name| name != &thread.body && !before_bodies.iter().any(|b| b == name))
            .collect();
        if !extras.is_empty() {
            let glued = run(
                "solid.combine",
                json!({"target": thread.body, "tools": extras, "operation": "join", "touching": "one_body", "name": "Rentrée : recollement"}),
            )?;
            features.extend(feature_of(&glued));
        }
        // Re-open the bore after the turn, leaving `paroi` behind the new shaft.
        if behind.is_some() {
            let hollow = run(
                "solid.cylinder",
                json!({
                    "diameter": 2.0 * need_behind,
                    "height": height + 0.4,
                    "base": add(base, scale(thread.axis, -0.2)),
                    "axis": thread.axis,
                    "operation": "cut",
                    "targets": [thread.body],
                    "name": "Alésage après rentrée"
                }),
            )?;
            features.extend(feature_of(&hollow));
        }

        let tip = if thread.up { thread.hi - 0.5 } else { thread.lo + 0.5 };
        let tip_point = add(add(thread.origin, scale(thread.axis, tip)), scale(across(thread.axis), shaft_r));
        let reference = Cylinder {
            index: 0,
            radius: shaft_r,
            axis: thread.axis,
            origin: thread.origin,
            centroid: add(thread.origin, scale(thread.axis, (thread.lo + thread.hi) / 2.0)),
            length: thread.hi - thread.lo,
            point: json!(tip_point),
        };
        let face = cylinders(&thread.body)?
            .into_iter()
            .filter(|face| (face.radius - shaft_r).abs() < 0.25 && coaxial(&reference, face))
            .min_by(|a, b| {
                let da = ((span(&reference, a).0 + span(&reference, a).1) / 2.0 - (thread.lo + thread.hi) / 2.0).abs();
                let db = ((span(&reference, b).0 + span(&reference, b).1) / 2.0 - (thread.lo + thread.hi) / 2.0).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .ok_or_else(|| invalid("alignement", "après la rentrée, la face à refileter est introuvable"))?;

        if preview {
            preview_grooves(thread.origin, thread.axis, &thread.body, (thread.lo, thread.hi), shaft_r, true, pitch)?;
        } else {
            let face_ref = json!({"type": "face", "body": thread.body, "index": face.index, "point": tip_point});
            let diameter = format!("{} mm", number_text(nominal));
            let (_result, _reply, folder) =
                thread_at("external", &diameter, &number_text(pitch), thread.jeu, &thread.hand, None, &face_ref)?;
            thread_folder = folder;
        }

        thread.nominal = nominal;
        thread.pitch = pitch;
        thread.runout = pitch;
        thread.source = "Filetage FDM modifié";

        if !preview {
            let mut threads = stored()?;
            threads.insert(
                thread.body.clone(),
                json!({
                    "body": thread.body,
                    "origin": thread.origin,
                    "axis": thread.axis,
                    "lo": round3(thread.lo),
                    "hi": round3(thread.hi),
                    "up": thread.up,
                    "external": true,
                    "nominal": nominal,
                    "pitch": pitch,
                    "clearance": thread.jeu,
                    "hand": thread.hand,
                    "runout": pitch,
                }),
            );
            run("document.metadata.set", json!({"key": METADATA_KEY, "value": threads}))?;
        }
    } else {
        // The male is already the flushed size (a second run). Still carry the wall down if the
        // bore below it was left wide: that lip is what breaks in print.
        let major = (nominal - 2.0 * thread.jeu).max(nominal * 0.9);
        let need_behind = (major / 2.0 - set.paroi).max(0.5);
        sunk = close_void(thread, set, need_behind, outer, &mut features)?;
    }

    Ok((outer, features, thread_folder, sunk))
}

fn listed_names(items: Option<&Value>) -> Vec<String> {
    items
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().or_else(|| item.get("name").and_then(|v| v.as_str())).map(str::to_string))
        .collect()
}

fn double_fond_names(design: &Value) -> Vec<String> {
    listed_names(design.get("bodies")).into_iter().filter(|name| name.starts_with("Double fond")).collect()
}

fn plugin_reason(error: PluginError) -> String {
    match error {
        PluginError::InvalidInput(failure) | PluginError::InvalidManifest(failure) => failure.reason,
        PluginError::CommandFailed(failure) => format!("{} : {}", failure.command, failure.reason),
        PluginError::PermissionDenied(reason) | PluginError::LimitExceeded(reason) | PluginError::Trap(reason) => reason,
        PluginError::Cancelled => "annulé".into(),
    }
}

/// Remove every double fond already in the design, including moves that only shift it aside.
/// Its plugin is not changed: the user makes the next one, which reads the new bore.
fn drop_double_fonds() -> Result<Vec<String>, PluginError> {
    let design = run("document.inspect", json!({"timeline": "summary", "bodies": "names", "measure": false}))?;
    let names = double_fond_names(&design);
    if names.is_empty() {
        return Ok(names);
    }
    let mut in_folder = Vec::new();
    let mut folders = Vec::new();
    for folder in design.get("timeline_folders").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(label) = folder.get("name").and_then(|v| v.as_str()) else { continue };
        if !label.starts_with("Double fond") {
            continue;
        }
        if let Some(id) = folder.get("id").and_then(|v| v.as_u64()) {
            folders.push(id);
        }
        in_folder.extend(folder.get("features").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_u64()));
    }
    let mut outside = Vec::new();
    for name in &names {
        let touched = run("model.body_features", json!({"body": name}))?;
        for feature in touched.get("bodies").and_then(|v| v.as_array()).into_iter().flatten().flat_map(|body| {
            body.get("features").and_then(|v| v.as_array()).into_iter().flatten()
        }) {
            let Some(id) = feature.get("id").and_then(|v| v.as_u64()) else { continue };
            if !in_folder.contains(&id) && !outside.contains(&id) {
                outside.push(id);
            }
        }
    }
    for feature in design.get("timeline").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(label) = feature.get("name").and_then(|v| v.as_str()) else { continue };
        let owned = label.starts_with("Double fond")
            || label.starts_with("Esquisse Double fond")
            || label.starts_with("Découpe Double fond")
            || label.starts_with("Chute Double fond")
            || label.starts_with("Jeu Double fond")
            || label.starts_with("Fraisures Double fond");
        let Some(id) = feature.get("id").and_then(|v| v.as_u64()) else { continue };
        if owned && !in_folder.contains(&id) && !outside.contains(&id) {
            outside.push(id);
        }
    }
    if !outside.is_empty() {
        run("timeline.delete", json!({"features": outside}))?;
    }
    if !folders.is_empty() {
        run("timeline.delete", json!({"groups": folders}))?;
    }
    Ok(names)
}

fn up_to_hundredth(x: f64) -> f64 {
    ((x - 1e-9) * 100.0).ceil() / 100.0
}

fn interference(cap: &str, body: &str) -> Result<f64, PluginError> {
    let raw = run("inspect.interference", json!({"bodies": [cap], "against": [body]}))?;
    Ok(raw
        .get("interferences")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("volume_mm3").and_then(|v| v.as_f64()))
        .sum())
}

fn turn_to(feature: u64, angle: f64) -> Result<(), PluginError> {
    run("timeline.edit", json!({"feature": feature, "set": {"angle": format!("{angle:.3} deg")}}))?;
    Ok(())
}

/// Turns the cap about the axis until its thread sits in the part's: every 30°, then halving around the best.
/// Refuses if the best angle still leaves more than `FIT_VOLUME` of clash — print would bind under load.
fn seat(cap: &str, thread: &Thread) -> Result<(u64, f64, f64, u32), PluginError> {
    let turn = run("solid.move", json!({"bodies": [cap], "axis": thread.axis, "origin": thread.origin, "angle": 0, "name": "Couvercle : calage du filet"}))?;
    let id = feature_of(&turn).ok_or_else(|| invalid("emboite", "le calage n'a pas été créé"))?;
    let mut tries = 1;
    let mut best = (0.0, interference(cap, &thread.body)?);
    let mut probe = |angle: f64, best: &mut (f64, f64)| -> Result<(), PluginError> {
        turn_to(id, angle)?;
        tries += 1;
        let volume = interference(cap, &thread.body)?;
        if volume < best.1 {
            *best = (angle, volume);
        }
        Ok(())
    };
    for step in 1..12 {
        if best.1 <= FIT_VOLUME {
            break;
        }
        probe(30.0 * step as f64, &mut best)?;
    }
    let mut span = 15.0;
    while best.1 > FIT_VOLUME && span > 0.5 {
        for angle in [best.0 - span, best.0 + span] {
            probe(angle, &mut best)?;
        }
        span /= 2.0;
    }
    turn_to(id, best.0)?;
    let volume = interference(cap, &thread.body)?;
    if volume > FIT_VOLUME {
        return Err(invalid(
            "emboite",
            format!(
                "après calage il reste {} mm³ d'interférence (seuil {} mm³) : les filets ne s'emboîtent pas librement. \
                 Vérifie le jeu FDM / le pas avant d'imprimer — sous contrainte ça forcerait.",
                round3(volume),
                FIT_VOLUME
            ),
        ));
    }
    Ok((id, best.0, volume, tries))
}

/// The cap turned top down and set beside the part, on the level of its lowest point.
fn lay_flat(cap: &str, thread: &Thread, middle: V, w: V, radius: f64, height: f64) -> Result<Option<u64>, PluginError> {
    let down = [0.0, 0.0, -1.0];
    let tilt = dot(w, down).clamp(-1.0, 1.0).acos().to_degrees();
    let pivot = if tilt > 179.0 { crate::filetage::across(w) } else { unit(cross(w, down)) };
    let measured = run("inspect.measure", json!({}))?;
    let bbox = measured
        .get("bodies")
        .and_then(|v| v.as_array())
        .and_then(|bodies| bodies.iter().find(|b| b.get("name").and_then(|v| v.as_str()) == Some(thread.body.as_str())))
        .and_then(|b| b.get("bbox"))
        .ok_or_else(|| invalid("a_plat", "la pièce ne se mesure pas"))?;
    let (Some(min), Some(max)) = (vec3(bbox.get("min")), vec3(bbox.get("max"))) else {
        return Err(invalid("a_plat", "la pièce ne se mesure pas"));
    };
    let goal = [max[0] + 10.0 + radius, (min[1] + max[1]) / 2.0, min[2] + height / 2.0];
    let laid = run(
        "solid.move",
        json!({
            "bodies": [cap],
            "axis": pivot,
            "origin": middle,
            "angle": if tilt < 1.0 { 0.0 } else { tilt },
            "translate": sub(goal, middle),
            "name": "Couvercle : à plat pour l'impression"
        }),
    )?;
    Ok(feature_of(&laid))
}

pub fn hints(params: &Value, design: &Value) -> Result<Value, PluginError> {
    let set = settings(params)?;
    let Some(thread) = thread_of(params, design, &set)? else {
        return Ok(json!({"emboite": {"hint": "Choisis le corps fileté."}}));
    };
    // Hook runs as read: opacity is applied in couvercle() (preview/execute), not here.
    let grip = grip(&thread, &set)?;
    let reach = usable_reach(&thread);
    let (least_diameter, sized, align_hint) = if thread.external && set.alignement == "rentrer" {
        let outer = outer_radius(&thread)?;
        let (nominal, pitch) = diameter_for_flush(outer, set.paroi, thread.jeu, thread.pitch)?;
        let flush = up_to_hundredth(2.0 * outer);
        let wall = outer - (nominal / 2.0 + thread.jeu);
        let sized = format!(
            "Au Ø{} mm de la pièce. Filet rentré en FDM90-{}x{} (paroi {} mm).",
            mm(flush),
            number_text(nominal),
            number_text(pitch),
            mm(wall)
        );
        let mut align = format!("Garde le Ø{} mm de la pièce ; le filet mâle est repris plus petit.", mm(flush));
        let shaft_r = ((nominal - 2.0 * thread.jeu).max(nominal * 0.9)) / 2.0;
        let need = (shaft_r - set.paroi).max(0.5);
        let reprise = match set.reprise.as_str() {
            "bas" => "L'alésage est réduit jusqu'en bas. Un congé raccorde le fond quand il y en a un.",
            "moitie" => "L'alésage est réduit jusqu'à mi-hauteur, puis un congé revient à la paroi.",
            _ => "L'alésage n'est réduit qu'au bord, et un congé revient à la paroi.",
        };
        if !open_bores(&thread, outer, need)?.is_empty() {
            align.push(' ');
            align.push_str(reprise);
            if !double_fond_names(design).is_empty() {
                align.push_str(" Le double fond actuel est supprimé, et Double fond se rouvre pour le refaire.");
            }
        }
        (flush, sized, align)
    } else {
        let least = up_to_hundredth(2.0 * least_radius(&thread, &set)?);
        let detail = if thread.external {
            format!("{} mm de paroi au fond du filet", mm(least / 2.0 - thread_root_radius(&thread)))
        } else {
            format!("tête de {} mm de large autour du filet", mm(least / 2.0 - thread.nominal / 2.0))
        };
        let sized = format!("Calculé : le plus étroit, {}. La pièce non filetée est élargie à ce Ø.", detail);
        let align = if thread.external {
            format!("Élargit la pièce au Ø{} mm du couvercle ; le filet reste.", mm(least))
        } else {
            "Bouchon : le diamètre est celui de sa tête.".to_string()
        };
        (least, sized, align)
    };
    let asked = if set.diametre > 0.0 { set.diametre } else { least_diameter };
    let radius = asked.max(least_diameter) / 2.0;
    let tall = if !thread.external {
        String::new()
    } else {
        match lid_height(&set, grip) {
            Ok((height, room)) if room > 0.01 => format!(" Hauteur {} mm, dont {} mm d'espace au-dessus du bord.", mm(height), mm(room)),
            Ok((height, _)) => format!(" Hauteur {} mm.", mm(height)),
            Err(_) => String::new(),
        }
    };
    let place = if set.emboite {
        "vissé dans la pièce — calage + contrôle d'interférence à l'exécution"
    } else if set.a_plat {
        "à plat à côté, prêt à imprimer"
    } else {
        "posé au-dessus de la pièce"
    };
    let text = format!(
        "Filet {} {} {} ({}), {} mm utilisables. {}. {} Ø{}, filet {} de même jeu et même sens, {} mm de prise, {} mm de dessus, {}.{}",
        if thread.external { "mâle" } else { "femelle" },
        designation(&thread),
        if thread.hand == "left" { "à gauche" } else { "à droite" },
        thread.source,
        mm(reach),
        align_hint,
        if thread.external { "Couvercle" } else { "Bouchon" },
        mm(2.0 * radius),
        if thread.external { "femelle" } else { "mâle" },
        mm(grip),
        mm(set.dessus),
        place,
        tall
    );
    let auto_grip = ((reach * 100.0) + 1e-9).floor() / 100.0;
    let gripped = format!(
        "Calculé : {} mm — toute la longueur mâle utilisable, pour fermer sans jeu. Tu peux raccourcir, pas dépasser.",
        mm(auto_grip)
    );
    let mut reply = json!({
        "emboite": {"hint": text},
        "alignement": {"hint": align_hint},
        "diametre": {"value": least_diameter, "hint": sized},
        "prise": {"value": auto_grip, "hint": gripped},
        "opacite": {
            "hint": format!(
                "Affichage seul du corps « {} » (pas du couvercle). {} % — baisse pour voir les filets à travers.",
                thread.body,
                set.opacite
            )
        },
    });
    if thread.external {
        let skirt = if set.alignement == "rentrer" {
            (thread.hi - thread.lo + TURN_MARGIN).max(grip)
        } else {
            grip
        };
        let least_height = up_to_hundredth(skirt + CEILING_GAP + set.dessus);
        let asked = if set.hauteur > 0.0 { set.hauteur } else { least_height };
        let told = if asked < least_height - FIT_DIAMETER {
            format!("Trop bas : le minimum est {} mm.", mm(least_height))
        } else if asked <= least_height + FIT_DIAMETER {
            if set.alignement == "rentrer" {
                format!(
                    "Calculé : jupe jusqu'à l'épaulement, plafond à {} mm du bord — Ø aligné en emboîté.",
                    mm(CEILING_GAP)
                )
            } else {
                format!(
                    "Calculé : fermeture étanche, le plafond à {} mm du bord. Plus haut : un espace libre au-dessus du bord.",
                    mm(CEILING_GAP)
                )
            }
        } else {
            format!("{} mm d'espace libre au-dessus du bord (minimum {} mm).", mm(asked - least_height), mm(least_height))
        };
        reply["hauteur"] = json!({"value": least_height, "hint": told});
    }
    Ok(reply)
}

pub fn couvercle(params: &Value, design: &Value) -> Result<String, PluginError> {
    let set = settings(params)?;
    let mut thread = thread_of(params, design, &set)?.ok_or_else(|| invalid("corps", "choisis le corps fileté"))?;
    let preview = is_preview()?;
    // Same ruse as double fond: dim the body that already exists (never the new yellow lid).
    dim_existing_body(&thread.body, if set.emboite { set.opacite } else { 100 }, preview)?;
    // Part-side edits (rentrer / élargir) sit before the FDM folder; the lid's own features
    // come after. timeline.group needs one contiguous run, so only the lid features are grouped.
    let mut part_features = Vec::new();
    let mut features = Vec::new();
    let mut folder = None;

    let mut reline = false;
    let radius = if thread.external && set.alignement == "rentrer" {
        // The re-thread folder stays on the part's timeline; do not fold it into the lid group.
        let (outer, extra, _made, sunk) = push_thread_in(&mut thread, &set, design, preview)?;
        part_features.extend(extra);
        reline = sunk;
        let least = outer;
        if set.diametre <= 0.0 {
            least
        } else if set.diametre < 2.0 * least - FIT_DIAMETER {
            return Err(invalid("diametre", format!("au moins Ø{} mm (Ø de la pièce)", mm(2.0 * least))));
        } else {
            set.diametre / 2.0
        }
    } else {
        let radius = cap_radius(&thread, &set)?;
        if thread.external && set.alignement == "elargir" {
            part_features.extend(widen_part(&thread, radius, design)?);
        }
        radius
    };
    let _ = part_features;
    // After rentrer the host may still hold a prise filled from pre-rethread hints — always cover
    // the final usable male so the box closes with no play. Otherwise honour a shorter typed prise.
    let grip = if set.alignement == "rentrer" && thread.external {
        let reach = usable_reach(&thread);
        if reach < 3.0 {
            return Err(invalid("prise", "le filet est trop court pour y visser un couvercle"));
        }
        reach
    } else {
        grip(&thread, &set)?
    };

    let u = thread.axis;
    let at = |t: f64| add(thread.origin, scale(u, t));
    let (free, w, side) = if thread.up { (thread.hi, u, 1.0) } else { (thread.lo, scale(u, -1.0), -1.0) };
    let thread_start = free - side * grip;
    // « rentrer »: jupe jusqu'à l'épaulement du col (le Ø couvercle comble l'anneau manquant).
    // « élargir »: même Ø que la pièce — la jupe ne peut pas descendre le long de la paroi.
    let flush_shoulder = set.alignement == "rentrer" && thread.external;
    let skirt = if flush_shoulder {
        (thread.hi - thread.lo + TURN_MARGIN).max(grip)
    } else {
        grip
    };
    let shell_t = free - side * skirt;
    let out = |t: f64, by: f64| add(at(t), scale(w, by));
    let (height, room) = if thread.external {
        lid_height(&set, skirt)?
    } else {
        (grip + CEILING_GAP + set.dessus, 0.0)
    };
    // Female covers the full usable male, the ceiling gap, and a short run into the top wall —
    // so the male never bottoms out and the rim seats first. Keep the dig ≤ dessus.
    let into_ceiling = set.dessus.min(0.5);
    let mate_depth = grip + CEILING_GAP + into_ceiling;
    let cap_zone = if thread.up { (thread_start, free) } else { (free, thread_start) };

    let (name, kind, middle) = if thread.external {
        let name = fresh_name("Couvercle", design, "bodies")?;
        let shell = run(
            "solid.cylinder",
            json!({"diameter": 2.0 * radius, "height": height, "base": at(shell_t), "axis": w, "body_name": name, "name": "Couvercle"}),
        )?;
        features.extend(feature_of(&shell));
        // Clearance over the runout / unthreaded neck under a shoulder-flush skirt.
        if flush_shoulder {
            let relief_h = (skirt - grip + 0.2).max(0.2);
            if relief_h > 0.15 {
                let relief = run(
                    "solid.cylinder",
                    json!({
                        "diameter": thread.nominal + 2.0 * thread.jeu + 0.6,
                        "height": relief_h,
                        "base": out(shell_t, -0.02),
                        "axis": w,
                        "operation": "cut",
                        "targets": [name],
                        "name": "Couvercle : dégagement col"
                    }),
                )?;
                features.extend(feature_of(&relief));
            }
        }
        let hole = run(
            "solid.cylinder",
            json!({"diameter": thread.nominal, "height": mate_depth + 0.2, "base": out(thread_start, -0.2), "axis": w, "operation": "cut", "targets": [name], "name": "Couvercle : trou"}),
        )?;
        features.extend(feature_of(&hole));
        if room > 0.01 {
            let space = run(
                "solid.cylinder",
                json!({"diameter": 2.0 * room_radius(&thread)?, "height": room + 0.1, "base": out(free, CEILING_GAP - 0.1), "axis": w, "operation": "cut", "targets": [name], "name": "Couvercle : espace au-dessus"}),
            )?;
            features.extend(feature_of(&space));
        }
        (name, "internal", out(shell_t, height / 2.0))
    } else {
        let name = fresh_name("Bouchon", design, "bodies")?;
        let head = run(
            "solid.cylinder",
            json!({"diameter": 2.0 * radius, "height": set.dessus, "base": out(free, CEILING_GAP), "axis": w, "body_name": name, "name": "Bouchon"}),
        )?;
        features.extend(feature_of(&head));
        let shaft = run(
            "solid.cylinder",
            json!({"diameter": thread.nominal, "height": mate_depth + 0.5, "base": out(free, -grip), "axis": w, "operation": "join", "targets": [name], "name": "Bouchon : tige"}),
        )?;
        features.extend(feature_of(&shaft));
        (name, "external", out(thread_start, height / 2.0))
    };

    let mut reply = json!({
        "corps": name,
        "piece": thread.body,
        "filetage": designation(&thread),
        "source": thread.source,
        "alignement": set.alignement,
        "diametre_mm": round3(2.0 * radius),
        "hauteur_mm": round3(height),
        "prise_mm": round3(grip),
        "espace_mm": round3(room),
    });

    // Thread the lid clear of the part (lift → filet → drop) so FDM never runs on overlapping solids,
    // then seat the screw angle. Same lift is kept when the lid stays above.
    let clear = skirt.max(grip) + ABOVE;
    let park = if !set.a_plat {
        let lifted = run(
            "solid.move",
            json!({"bodies": [name], "axis": u, "origin": thread.origin, "angle": 0, "translate": scale(w, clear), "name": "Couvercle : au-dessus"}),
        )?;
        features.extend(feature_of(&lifted));
        true
    } else {
        false
    };

    if preview {
        preview_grooves(thread.origin, u, &name, cap_zone, thread.nominal / 2.0, thread.external, thread.pitch)?;
    } else {
        let face = cylinders(&name)?
            .into_iter()
            .find(|face| (face.radius - thread.nominal / 2.0).abs() < 0.05)
            .ok_or_else(|| invalid("corps", "la face à fileter du couvercle est introuvable"))?;
        let face_ref = json!({"type": "face", "body": name, "index": face.index, "point": face.point});
        let (_, threaded, made) = crate::filetage::thread(kind, &number_text(thread.pitch), thread.jeu, &thread.hand, None, &face_ref)?;
        if folder.is_none() {
            folder = made;
        }
        reply["resultat"] = threaded;
    }

    if set.emboite {
        if park {
            let dropped = run(
                "solid.move",
                json!({"bodies": [name], "axis": u, "origin": thread.origin, "angle": 0, "translate": scale(w, -clear), "name": "Couvercle : en place"}),
            )?;
            features.extend(feature_of(&dropped));
        }
        if preview {
            // Aperçu: keep field edits snappy — measure fit at the current angle, no long search.
            let volume = interference(&name, &thread.body)?;
            reply["interference_mm3"] = json!(round3(volume));
            reply["emboite_ok"] = json!(volume <= FIT_VOLUME);
            if volume > FIT_VOLUME {
                reply["emboite_note"] = json!(format!(
                    "Aperçu : {} mm³ d'interférence — Exécuter calera l'angle et refusera s'il en reste.",
                    round3(volume)
                ));
            }
        } else {
            // Exécuter: full seat + hard refuse if anything would bind under load.
            let (turn, angle, volume, tries) = seat(&name, &thread)?;
            features.push(turn);
            reply["calage_deg"] = json!(round3(angle));
            reply["interference_mm3"] = json!(round3(volume));
            reply["essais_calage"] = json!(tries);
            reply["emboite_ok"] = json!(true);
        }
        reply["opacite_piece"] = json!(set.opacite);
    } else if set.a_plat {
        features.extend(lay_flat(&name, &thread, middle, w, radius, height)?);
    }
    // else: already parked above for the non-screwed / non-flat case
    reply["position"] = json!(if set.emboite { "vissé" } else if set.a_plat { "à plat" } else { "au-dessus" });

    if !preview {
        let _ = run(
            "timeline.group",
            json!({
                "name": format!("{} fileté {} Ø{}", if thread.external { "Couvercle" } else { "Bouchon" }, designation(&thread), mm(2.0 * radius)),
                "features": features,
                "groups": folder.into_iter().collect::<Vec<_>>()
            }),
        );
    }
    if reline && !preview {
        let removed = drop_double_fonds()?;
        if !removed.is_empty() {
            reply["double_fond_retire"] = json!(removed);
            let note = match open_double_fond() {
                Ok(()) => "retiré : Double fond s'ouvre pour le refaire sur le nouvel alésage".to_string(),
                Err(error) => format!("retiré. Ouvre Double fond dans Insert fileté à chaud pour le refaire. {}", plugin_reason(error)),
            };
            reply["double_fond"] = json!(note);
        }
    }
    Ok(reply.to_string())
}
