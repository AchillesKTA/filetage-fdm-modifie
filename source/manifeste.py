# -*- coding: utf-8 -*-
"""Write plugin.json for Filetage FDM modifié and pack the plugin folder `dev/` (and a zip)."""
import json
import os
import shutil
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ID = "filetage-fdm-modifie"
NAME = "Filetage FDM modifié"
VERSION = "1.8.4"
HERE = Path(__file__).resolve().parent
COMPONENT = Path(os.environ["TEMP"]) / "filetage-apparie-component.wasm"
FDM = Path(os.environ["LOCALAPPDATA"]) / "SolidCraft/plugins/fdm90-threads/plugin.json"

fdm_props = next(e for e in json.loads(FDM.read_text(encoding="utf-8"))["runtime"]["entries"] if e["name"] == "thread")["input_schema"]["properties"]
pitches = sorted({float(o["const"]) for o in fdm_props["pitch"]["oneOf"] if o["const"] != "auto"})
clearances = fdm_props["clearance"]["enum"]


def number_text(value):
    return f"{value:g}"


filetage = {
    "name": "filetage",
    "effect": "edit",
    "dialog_hook": True,
    "slots": [{"kind": "ribbon", "name": "Model", "label": NAME}, {"kind": "menu", "name": NAME}],
    "input_schema": {
        "type": "object",
        "title": NAME,
        "x-solidcraft-field-order": "declared",
        "description": (
            "Le filet de Filetages FDM, plus ce qu'il faut autour. Sur une pièce creuse, la cloison ajoute derrière "
            "le filet la matière qui manque pour garder l'épaisseur voulue au fond du filet. Ensuite, Couvercle fileté "
            "fait le couvercle qui s'y visse."
        ),
        "properties": {
            "corps": {
                "type": "array",
                "title": "Corps à fileter",
                "description": "Le corps : son extérieur reçoit un filet mâle, ou son trou un filet femelle (selon le type). Une face ronde choisie seule est filetée elle-même.",
                "maxItems": 1,
                "x-solidcraft-selection": {"version": 1, "accept": ["body", "face"]},
            },
            "type": {
                "type": "string",
                "title": "Type de filet",
                "default": "auto",
                "oneOf": [
                    {"const": "auto", "title": "automatique (mâle sur l'extérieur)"},
                    {"const": "external", "title": "mâle, sur l'extérieur"},
                    {"const": "internal", "title": "femelle, dans le trou"},
                ],
            },
            "pas": {
                "type": "string",
                "title": "Pas (mm)",
                "description": "Automatique : le plus fin de la table FDM pour ce diamètre.",
                "default": "auto",
                "oneOf": [{"const": "auto", "title": "automatique (le plus fin)"}] + [{"const": number_text(p)} for p in pitches],
            },
            "jeu": {
                "type": "string",
                "title": "Classe de jeu",
                "description": fdm_props["clearance"].get("description", "Jeu d'impression en mm."),
                "default": fdm_props["clearance"].get("default", "0.100"),
                "enum": clearances,
            },
            "hand": {
                "type": "string",
                "title": "Sens",
                "default": "right",
                "oneOf": [{"const": "right", "title": "à droite"}, {"const": "left", "title": "à gauche"}],
            },
            "cote": {
                "type": "string",
                "title": "Côté du filet",
                "description": "Bout libre : l'ouverture de la pièce (le haut d'un pot). En haut / en bas : tu imposes le côté, même si ce n'est pas le bout libre.",
                "default": "libre",
                "oneOf": [
                    {"const": "libre", "title": "bout libre (auto)"},
                    {"const": "haut", "title": "en haut"},
                    {"const": "bas", "title": "en bas"},
                ],
            },
            "longueur": {
                "type": "number",
                "title": "Longueur filetée (mm)",
                "description": "0 : toute la face. Sinon la longueur sur le côté choisi, celle sur laquelle un couvercle pourra se visser.",
                "default": 0,
                "minimum": 0,
                "maximum": 500,
            },
            "cloison": {
                "type": "boolean",
                "title": "Cloison derrière le filet",
                "description": "Sur une pièce creuse : ajoute la matière qui manque derrière le filet, avec des bouts à 45° qui s'impriment sans support.",
                "default": True,
            },
            "cloison_epaisseur": {
                "type": "number",
                "title": "Paroi au fond du filet (mm)",
                "description": "La matière qui reste derrière le filet, au point le plus fin. 1,6 mm = 4 passages d'une buse de 0,4.",
                "default": 1.6,
                "minimum": 0.4,
                "maximum": 20,
                "x-solidcraft-visible-when": {"field": "cloison", "eq": True},
            },
        },
    },
}

couvercle = {
    "name": "couvercle",
    "effect": "edit",
    "dialog_hook": True,
    "slots": [{"kind": "ribbon", "name": "Model", "label": "Couvercle fileté"}, {"kind": "menu", "name": "Couvercle fileté"}],
    "input_schema": {
        "type": "object",
        "title": "Couvercle fileté",
        "x-solidcraft-field-order": "declared",
        "description": (
            "Le couvercle reprend le filet de la pièce et ferme sans jeu. "
            "Coche Aperçu : changer une valeur (puis quitter la case) met à jour l'aperçu sans Exécuter. "
            "Exécuter valide pour de bon (et vérifie l'emboîtement). "
            "Deux façons d'affleurer les Ø : rentrer le filet, ou élargir la pièce."
        ),
        "properties": {
            "corps": {
                "type": "array",
                "title": "Corps fileté",
                "maxItems": 1,
                "x-solidcraft-selection": {"version": 1, "accept": ["body", "face"]},
            },
            "alignement": {
                "type": "string",
                "title": "Ø couvercle / pièce",
                "description": (
                    "Élargir : le filet reste, une bague s'ajoute sur la partie non filetée pour égaler le Ø du couvercle. "
                    "Rentrer : la pièce garde son Ø, le filet est repris plus petit (avec Filetage FDM modifié), "
                    "le couvercle fait exactement ce Ø. L'alésage trop large est réduit (jusqu'en bas, "
                    "à mi-hauteur ou au bord) et un congé le raccorde à la paroi, sinon le filet rentré "
                    "reste dans le vide. Un double fond déjà posé est retiré, et Double fond se rouvre pour le refaire."
                ),
                "default": "rentrer",
                "oneOf": [
                    {"const": "rentrer", "title": "garder le Ø de la pièce (rentrer le filet)"},
                    {"const": "elargir", "title": "élargir la pièce au Ø du couvercle"},
                ],
            },
            "reprise": {
                "type": "string",
                "title": "Reprise de la paroi",
                "description": (
                    "Le filet rentré est plus petit que l'alésage : sans reprise, un vide reste entre le filet et la boîte. "
                    "Jusqu'en bas : tout l'alésage, avec un congé au fond s'il y a un fond. "
                    "Jusqu'à la moitié : la moitié de la hauteur, puis un congé vers la paroi. "
                    "Au bord : seulement le bord du filet, relié par un congé."
                ),
                "default": "bas",
                "oneOf": [
                    {"const": "bas", "title": "jusqu'en bas"},
                    {"const": "moitie", "title": "jusqu'à la moitié"},
                    {"const": "bord", "title": "au bord"},
                ],
                "x-solidcraft-visible-when": {"field": "alignement", "eq": "rentrer"},
            },
            "emboite": {
                "type": "boolean",
                "title": "Emboîté (vissé) dans la pièce",
                "description": (
                    "Cale l'angle du filet et refuse s'il reste de l'interférence : tu ne valides pas un emboîtement "
                    "qui forcerait à l'impression. Décoché : le couvercle est posé au-dessus de la pièce."
                ),
                "default": False,
            },
            "opacite": {
                "type": "number",
                "title": "Opacité du corps (%)",
                "description": (
                    "Transparence du corps déjà fileté (pas du couvercle) : même logique que le double fond. "
                    "Vue modèle seulement, pas l'export. Baisse pour voir les filets emboîtés à travers la pièce."
                ),
                "default": 35,
                "minimum": 10,
                "maximum": 100,
                "multipleOf": 5,
                "x-solidcraft-visible-when": {"field": "emboite", "eq": True},
            },
            "a_plat": {
                "type": "boolean",
                "title": "À plat à côté, prêt à imprimer",
                "description": "Au lieu d'au-dessus : retourné, posé sur son dessus à côté de la pièce.",
                "default": False,
                "x-solidcraft-visible-when": {"field": "emboite", "eq": False},
            },
            "paroi": {
                "type": "number",
                "title": "Paroi du couvercle (mm)",
                "description": "La matière derrière le filet du couvercle, au fond du filet.",
                "default": 1.6,
                "minimum": 0.4,
                "maximum": 20,
            },
            "diametre": {
                "type": "number",
                "title": "Diamètre du couvercle (mm)",
                "description": (
                    "Rempli selon l'alignement : Ø de la pièce si tu rentres le filet, ou le plus étroit qui garde la paroi "
                    "si tu élargis. Tu peux l'agrandir encore ; jamais plus petit que ce minimum. Pour un bouchon : sa tête."
                ),
                "default": 0,
                "minimum": 0,
                "maximum": 2000,
            },
            "dessus": {
                "type": "number",
                "title": "Épaisseur du dessus (mm)",
                "default": 2,
                "minimum": 0.6,
                "maximum": 20,
            },
            "prise": {
                "type": "number",
                "title": "Longueur vissée (mm)",
                "description": (
                    "Remplie avec toute la longueur mâle utilisable (filet de la pièce moins le début de filet). "
                    "Ainsi le femelle n'est pas trop court et le mâle ne dépasse pas. Tu peux raccourcir à la main."
                ),
                "default": 0,
                "minimum": 0,
                "maximum": 500,
            },
            "hauteur": {
                "type": "number",
                "title": "Hauteur du couvercle (mm)",
                "description": (
                    "Remplie pour une fermeture étanche et flush : jupe jusqu'à l'épaulement du col + 0,2 mm + le dessus. "
                    "Plus haut : un espace libre au-dessus du bord ; le bord bute toujours au même endroit."
                ),
                "default": 0,
                "minimum": 0,
                "maximum": 1000,
            },
            "hand": {
                "type": "string",
                "title": "Sens (filet fait avec Filetages FDM seul)",
                "description": "Un filet fait avec Filetage FDM modifié garde son propre sens.",
                "default": "right",
                "oneOf": [{"const": "right", "title": "à droite"}, {"const": "left", "title": "à gauche"}],
            },
        },
    },
}

manifest = {
    "id": ID,
    "name": NAME,
    "version": VERSION,
    "description": "Filetages FDM avec une cloison derrière le filet, et Couvercle fileté : le couvercle au filet complémentaire exact.",
    "capabilities": ["commands@0.1", "dialog@0.1"],
    "runtime": {
        "module": f"{ID}.wasm",
        "commands": [
            "document.inspect",
            "document.metadata",
            "document.metadata.set",
            "timeline.inspect",
            "timeline.edit",
            "timeline.group",
            "timeline.delete",
            "model.body_features",
            "inspect.measure",
            "inspect.interference",
            "model.faces",
            "solid.cylinder",
            "solid.combine",
            "solid.remove",
            "solid.move",
            "solid.revolve",
            "sketch.create",
            "sketch.line",
            "sketch.finish",
            "browser.opacity",
            "appearance.assign",
            "plugin.grants",
            "plugin.preview",
            "plugin.run",
        ],
        "permissions": {"command_groups": ["plugin"], "files": []},
        "entries": [filetage, couvercle],
        "limits": {"fuel": 2000000000, "memory_mib": 64, "deadline_ms": 30000},
    },
}

dev = HERE / "dev" / ID
dev.mkdir(parents=True, exist_ok=True)
(dev / "plugin.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
shutil.copyfile(COMPONENT, dev / f"{ID}.wasm")
zip_path = HERE.parent / "paquets" / f"{ID}-{VERSION}.zip"
with ZipFile(zip_path, "w", compression=ZIP_DEFLATED) as archive:
    archive.write(dev / "plugin.json", "plugin.json")
    archive.write(dev / f"{ID}.wasm", f"{ID}.wasm")
if "--quiet" not in sys.argv:
    print("dev", dev, "zip", zip_path)
