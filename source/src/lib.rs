wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use craft::plugin::commands;
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::dialog_provider::Guest as DialogGuest;
use exports::craft::plugin::entry::Guest as EntryGuest;
use serde_json::{Value, json};

mod couvercle;
mod filetage;
mod geom;

const FDM_PATH: &str = r"C:\Users\ACHILLES\AppData\Local\SolidCraft\plugins\fdm90-threads";
const GESTIONNAIRE_PATH: &str = r"C:\Users\ACHILLES\AppData\Local\SolidCraft\plugins\gestionnaire-plugiciels";

struct Plugin;

impl EntryGuest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let parsed: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
        match entry.as_str() {
            "filetage" => filetage::filetage(&parsed, &inspect()?),
            "couvercle" => couvercle::couvercle(&parsed, &inspect()?),
            _ => Err(invalid("entry", format!("entrée inconnue : {entry}"))),
        }
    }
}

impl DialogGuest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        let parsed: Value = serde_json::from_str(&values).unwrap_or(Value::Null);
        let (field, found) = match entry.as_str() {
            "filetage" => ("type", inspect().and_then(|design| filetage::hints(&parsed, &design))),
            "couvercle" => ("emboite", inspect().and_then(|design| couvercle::hints(&parsed, &design))),
            _ => return Ok("{}".into()),
        };
        let hints = match found {
            Ok(hints) => hints,
            Err(PluginError::InvalidInput(failure)) => json!({field: {"hint": failure.reason}}),
            Err(_) => json!({field: {"hint": "Choisis le corps."}}),
        };
        Ok(hints.to_string())
    }
}

fn inspect() -> Result<Value, PluginError> {
    run("document.inspect", json!({"timeline": "summary", "bodies": "names", "measure": false}))
}

fn names_in(design: &Value, key: &str) -> Vec<String> {
    design
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().or_else(|| item.get("name").and_then(|v| v.as_str())).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// `base`, or `base 2`, `base 3`… the first not already among the design's `key` (bodies, sketches).
pub(crate) fn fresh_name(base: &str, design: &Value, key: &str) -> Result<String, PluginError> {
    let names = names_in(design, key);
    if !names.iter().any(|name| name == base) {
        return Ok(base.to_string());
    }
    (2..100)
        .map(|index| format!("{base} {index}"))
        .find(|candidate| !names.iter().any(|name| name == candidate))
        .ok_or_else(|| invalid("couvercle", format!("trop de « {base} » déjà nommés")))
}

/// Filetages FDM's own `thread` entry, run on one face.
pub(crate) fn thread_with(kind: &str, diameter: &str, pitch: &str, clearance: &str, hand: &str, shank: Option<f64>, face: &Value) -> Result<Value, PluginError> {
    let mut params = json!({
        "remember": false,
        "make": "thread",
        "face": [face],
        "type": kind,
        "diameter": diameter,
        "pitch": pitch,
        "clearance": clearance,
        "chamfer": "auto",
        "chamfer_size": 1,
        "hand": hand,
        "rod_length": 30,
        "axis": "Z",
        "base_x": 0,
        "base_y": 0,
        "base_z": 0,
        "faces": [face, face],
        "style": "bayonet",
        "lugs": 3,
        "turn": "auto",
        "close": "clockwise",
        "depth": 1.8,
        "tl_clearance": 0.2,
        "detent": true,
        "full_height": false
    });
    if let Some(shank) = shank {
        params["shank"] = json!(shank);
    }
    run("plugin.run", json!({"path": FDM_PATH, "approval": fdm_approval()?, "entry": "thread", "named": true, "params": params}))
}

fn fdm_approval() -> Result<String, PluginError> {
    grant_of("fdm90-threads", "Filetages FDM n'est pas installé : ce plugiciel s'en sert pour tailler le filet")
}

pub(crate) fn grant_of(id: &str, missing: &str) -> Result<String, PluginError> {
    let raw = run("plugin.grants", json!({}))?;
    raw.get("grants")
        .and_then(|v| v.as_array())
        .and_then(|grants| {
            grants.iter().find_map(|grant| {
                (grant.get("id").and_then(|v| v.as_str()) == Some(id))
                    .then(|| grant.get("package_hash").and_then(|v| v.as_str()).map(str::to_string))
                    .flatten()
            })
        })
        .ok_or_else(|| invalid("plugin", missing))
}

/// Ask the plugin launcher to open Double fond. The lid plugin cannot open that dialog itself.
pub(crate) fn open_double_fond() -> Result<(), PluginError> {
    let approval = grant_of(
        "gestionnaire-plugiciels",
        "Le gestionnaire de plugiciels n'est pas installé : ouvre Double fond à la main (Insert fileté à chaud)",
    )?;
    run(
        "plugin.run",
        json!({
            "path": GESTIONNAIRE_PATH,
            "approval": approval,
            "entry": "ouvrir",
            "named": true,
            "params": {"cible": "insert-filete/fond"}
        }),
    )?;
    Ok(())
}

pub(crate) fn run(command: &str, args: Value) -> Result<Value, PluginError> {
    match commands::run(command, &args.to_string()) {
        Ok(reply) => Ok(serde_json::from_str(&reply).unwrap_or(Value::String(reply))),
        Err(PluginError::CommandFailed(failure)) => Err(invalid(command, format!("{} : {}", failure.command, failure.reason))),
        Err(PluginError::PermissionDenied(reason)) => Err(invalid(command, reason)),
        Err(other) => Err(other),
    }
}

pub(crate) fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

export!(Plugin);
