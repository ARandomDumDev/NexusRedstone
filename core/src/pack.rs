//! Builds the unified resource pack as a deterministic, uncompressed zip.

use std::collections::BTreeMap;

use serde_json::json;
use sha1::{Digest, Sha1};

use crate::protocol::Model;
use crate::registry::Registry;

/// Resource pack formats with item model definitions, by Minecraft release.
pub const FORMATS: [(&str, u32); 9] = [
    ("1.21.4", 46),
    ("1.21.5", 55),
    ("1.21.8", 64),
    ("1.21.10", 69),
    ("1.21.11", 75),
    ("26.1", 84),
    ("26.2", 88),
    ("26.3", 97),
    ("26.4", 104),
];

pub struct Pack {
    pub bytes: Vec<u8>,
    pub sha1: String,
}

fn mcmeta(description: &str) -> Vec<u8> {
    let (min, max) = (FORMATS[0].1, FORMATS[FORMATS.len() - 1].1);
    // Clients before 1.21.9 read pack_format; newer ones read min/max_format.
    json!({ "pack": {
        "description": description,
        "pack_format": min,
        "supported_formats": [min, max],
        "min_format": min,
        "max_format": max,
    }})
    .to_string()
    .into_bytes()
}

pub fn files(registry: &Registry, description: &str) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::from([("pack.mcmeta".to_string(), mcmeta(description))]);
    for content in registry.contents() {
        let ns = &content.namespace;
        for asset in &content.assets {
            out.insert(format!("assets/{ns}/{}", asset.path), asset.bytes.clone());
        }
        for item in &content.items {
            let name = &item.name;
            let model = match &item.model {
                Model::Flat(t) => flat("minecraft:item/generated", ns, t),
                Model::Handheld(t) => flat("minecraft:item/handheld", ns, t),
                Model::Json(json) => sized(json),
            };
            out.insert(format!("assets/{ns}/models/item/{name}.json"), model);
            let definition = json!({ "model": {
                "type": "minecraft:model",
                "model": format!("{ns}:item/{name}"),
            }});
            out.insert(
                format!("assets/{ns}/items/{name}.json"),
                definition.to_string().into_bytes(),
            );
        }
    }
    out
}

/// Gives a 3D model vanilla block sizes in hand, on the ground and in menus.
/// Without a parent it would be drawn as a full block in the player's hand.
/// Anything the model defines itself still wins.
fn sized(model: &str) -> Vec<u8> {
    match serde_json::from_str::<serde_json::Value>(model) {
        Ok(mut value) if value.get("elements").is_some() && value.get("parent").is_none() => {
            value["parent"] = json!("minecraft:block/block");
            value.to_string().into_bytes()
        }
        _ => model.as_bytes().to_vec(),
    }
}

fn flat(parent: &str, ns: &str, texture: &str) -> Vec<u8> {
    json!({ "parent": parent, "textures": { "layer0": format!("{ns}:{texture}") } })
        .to_string()
        .into_bytes()
}

pub fn build(registry: &Registry, description: &str) -> Pack {
    let bytes = zip(&files(registry, description));
    let sha1 = Sha1::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Pack { bytes, sha1 }
}

/// A "stored" zip with fixed timestamps: identical input gives an identical hash.
fn zip(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    let u16 = |v: &mut Vec<u8>, n: u16| v.extend(n.to_le_bytes());
    let u32 = |v: &mut Vec<u8>, n: u32| v.extend(n.to_le_bytes());
    for (name, data) in files {
        let offset = out.len() as u32;
        let (crc, size, len) = (crc32fast::hash(data), data.len() as u32, name.len() as u16);
        // version, flags, method, time, date (1980-01-01)
        let common = |v: &mut Vec<u8>| {
            for n in [20, 0, 0, 0, 0x21] {
                u16(v, n);
            }
            for n in [crc, size, size] {
                u32(v, n);
            }
            u16(v, len);
            u16(v, 0);
        };
        u32(&mut out, 0x0403_4b50);
        common(&mut out);
        out.extend(name.as_bytes());
        out.extend(data);

        u32(&mut central, 0x0201_4b50);
        u16(&mut central, 20);
        common(&mut central);
        for _ in 0..3 {
            u16(&mut central, 0);
        }
        u32(&mut central, 0);
        u32(&mut central, offset);
        central.extend(name.as_bytes());
    }
    let (start, size, count) = (out.len() as u32, central.len() as u32, files.len() as u16);
    out.extend(central);
    u32(&mut out, 0x0605_4b50);
    for n in [0, 0, count, count] {
        u16(&mut out, n);
    }
    u32(&mut out, size);
    u32(&mut out, start);
    u16(&mut out, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::sample;

    #[test]
    fn models_get_block_sizes() {
        let out = String::from_utf8_lossy(&sized(r#"{"elements":[]}"#)).into_owned();
        assert!(out.contains("minecraft:block/block"));
        assert_eq!(
            sized(r#"{"parent":"a","elements":[]}"#),
            br#"{"parent":"a","elements":[]}"#
        );
    }

    #[test]
    fn deterministic_and_order_independent() {
        let (mut a, mut b) = (Registry::default(), Registry::default());
        for ns in ["x", "y"] {
            assert!(a.register("p", sample(ns)).is_ok());
        }
        for ns in ["y", "x"] {
            assert!(b.register("p", sample(ns)).is_ok());
        }
        assert_eq!(build(&a, "d").sha1, build(&b, "d").sha1);
        let names = files(&a, "d");
        assert!(names.contains_key("assets/x/items/ruby.json"));
        assert!(names.contains_key("assets/y/textures/item/ruby.png"));
        if let Ok(path) = std::env::var("PACK_OUT") {
            assert!(std::fs::write(path, build(&a, "d").bytes).is_ok());
        }
    }
}
