//! Geometry shared by the threads: vectors, the round faces of a body, and Filetages FDM's table.

use serde_json::{Value, json};

use crate::{PluginError, run};

/// Filetages FDM's table: nominal diameter and its pitches, finest first.
pub(crate) const TABLE: &[(f64, &[f64])] = &[
    (3.0, &[1.0]),
    (4.0, &[1.0, 1.5]),
    (5.0, &[1.0, 1.5]),
    (6.0, &[1.0, 1.25]),
    (8.0, &[1.5]),
    (9.0, &[1.5, 2.0]),
    (10.0, &[1.5, 2.0]),
    (11.0, &[2.0, 3.0]),
    (12.0, &[2.0, 3.0]),
    (14.0, &[2.0, 3.0]),
    (16.0, &[2.0, 3.0, 4.0]),
    (18.0, &[2.0, 3.0, 4.0]),
    (20.0, &[2.0, 3.0, 4.0]),
    (22.0, &[3.0, 5.0, 8.0]),
    (24.0, &[3.0, 5.0, 8.0]),
    (26.0, &[3.0, 5.0, 8.0]),
    (28.0, &[3.0, 5.0, 8.0]),
    (30.0, &[3.0, 6.0, 10.0]),
    (32.0, &[3.0, 6.0, 10.0]),
    (34.0, &[3.0, 6.0, 10.0]),
    (36.0, &[3.0, 6.0, 10.0]),
    (38.0, &[3.0, 7.0, 10.0]),
    (40.0, &[3.0, 7.0, 10.0]),
    (42.0, &[3.0, 7.0, 10.0]),
    (44.0, &[3.0, 7.0, 12.0]),
    (46.0, &[3.0, 8.0, 12.0]),
    (48.0, &[3.0, 8.0, 12.0]),
    (50.0, &[3.0, 8.0, 12.0]),
    (52.0, &[3.0, 8.0, 12.0]),
    (55.0, &[3.0, 9.0, 14.0]),
    (60.0, &[3.0, 9.0, 14.0]),
    (65.0, &[4.0, 10.0, 16.0]),
    (70.0, &[4.0, 10.0, 16.0]),
    (75.0, &[4.0, 10.0, 16.0]),
    (80.0, &[4.0, 10.0, 16.0]),
    (85.0, &[4.0, 12.0, 18.0]),
    (90.0, &[4.0, 12.0, 18.0]),
    (95.0, &[4.0, 12.0, 18.0]),
    (100.0, &[4.0, 12.0, 20.0]),
    (105.0, &[4.0, 12.0, 20.0]),
    (110.0, &[4.0, 12.0, 20.0]),
    (115.0, &[6.0, 12.0, 14.0, 22.0]),
    (120.0, &[6.0, 12.0, 14.0, 22.0]),
    (125.0, &[6.0, 12.0, 14.0, 22.0]),
    (130.0, &[6.0, 12.0, 14.0, 22.0]),
    (135.0, &[6.0, 12.0, 14.0, 24.0]),
    (140.0, &[6.0, 12.0, 14.0, 24.0]),
    (145.0, &[6.0, 12.0, 14.0, 24.0]),
    (150.0, &[6.0, 12.0, 16.0, 24.0]),
    (155.0, &[6.0, 12.0, 16.0, 24.0]),
    (160.0, &[6.0, 12.0, 16.0, 28.0]),
    (165.0, &[6.0, 12.0, 16.0, 28.0]),
    (170.0, &[6.0, 12.0, 16.0, 28.0]),
    (175.0, &[8.0, 12.0, 16.0, 28.0]),
    (180.0, &[8.0, 12.0, 18.0, 28.0]),
    (185.0, &[8.0, 12.0, 18.0, 24.0, 32.0]),
    (190.0, &[8.0, 12.0, 18.0, 24.0, 32.0]),
    (195.0, &[8.0, 12.0, 18.0, 24.0, 32.0]),
    (200.0, &[8.0, 12.0, 18.0, 24.0, 32.0]),
    (205.0, &[4.0]),
    (210.0, &[4.0, 8.0, 12.0, 20.0, 24.0, 36.0]),
    (215.0, &[4.0]),
    (220.0, &[4.0, 8.0, 12.0, 20.0, 24.0, 36.0]),
    (230.0, &[4.0, 8.0, 12.0, 20.0, 24.0, 36.0]),
    (235.0, &[4.0]),
    (240.0, &[4.0, 8.0, 12.0, 20.0, 22.0, 24.0, 36.0]),
    (250.0, &[4.0, 12.0, 22.0, 24.0, 40.0]),
    (260.0, &[4.0, 12.0, 20.0, 22.0, 24.0, 40.0]),
    (270.0, &[12.0, 24.0, 40.0]),
    (275.0, &[4.0]),
    (280.0, &[4.0, 12.0, 24.0, 40.0]),
    (290.0, &[4.0, 12.0, 24.0, 44.0]),
    (295.0, &[4.0]),
    (300.0, &[4.0, 12.0, 24.0, 44.0]),
    (310.0, &[5.0]),
    (315.0, &[5.0]),
    (320.0, &[5.0, 12.0, 24.0, 44.0]),
];

pub(crate) type V = [f64; 3];

pub(crate) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn scale(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn unit(a: V) -> V {
    let n = dot(a, a).sqrt();
    if n < 1e-12 { [0.0, 0.0, 1.0] } else { scale(a, 1.0 / n) }
}
pub(crate) fn vec3(value: Option<&Value>) -> Option<V> {
    let items = value?.as_array()?;
    Some([items.first()?.as_f64()?, items.get(1)?.as_f64()?, items.get(2)?.as_f64()?])
}
pub(crate) fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
pub(crate) fn mm(x: f64) -> String {
    let text = format!("{x:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.replace('.', ",")
}
pub(crate) fn number_text(x: f64) -> String {
    let text = format!("{x:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(crate) struct Cylinder {
    pub index: u64,
    pub radius: f64,
    pub axis: V,
    pub origin: V,
    pub centroid: V,
    pub length: f64,
    pub point: Value,
}

pub(crate) fn cylinders(body: &str) -> Result<Vec<Cylinder>, PluginError> {
    let raw = run("model.faces", json!({"body": body}))?;
    let mut found = Vec::new();
    for face in raw.get("faces").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(cyl) = face.get("cylinder") else { continue };
        let (Some(radius), Some(axis), Some(origin), Some(centroid), Some(area)) = (
            cyl.get("radius").and_then(|v| v.as_f64()),
            vec3(cyl.get("axis")),
            vec3(cyl.get("origin")),
            vec3(face.get("centroid")),
            face.get("area").and_then(|v| v.as_f64()),
        ) else {
            continue;
        };
        found.push(Cylinder {
            index: face.get("index").and_then(|v| v.as_u64()).unwrap_or(0),
            radius,
            axis: unit(axis),
            origin,
            centroid,
            length: area / (std::f64::consts::TAU * radius),
            point: face.get("point").cloned().unwrap_or(json!([0, 0, 0])),
        });
    }
    Ok(found)
}

pub(crate) fn coaxial(a: &Cylinder, b: &Cylinder) -> bool {
    let c = cross(a.axis, b.axis);
    let off = sub(b.origin, a.origin);
    let radial = sub(off, scale(a.axis, dot(off, a.axis)));
    dot(c, c).sqrt() < 1e-6 && dot(radial, radial).sqrt() < 0.01
}

