//! Who owns what. Validation is all-or-nothing, so a bad pack changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use crate::protocol::{Content, Item, Kind, Model};

const RESERVED: [&str; 3] = ["minecraft", "nexusbridge", "realms"];
const ALLOWED: [&str; 7] = [
    "items/",
    "textures/",
    "models/",
    "sounds/",
    "lang/",
    "font/",
    "equipment/",
];
const MAX_CONTENT_BYTES: usize = 16 * 1024 * 1024;

struct Entry {
    owner: String,
    content: Content,
}

#[derive(Default)]
pub struct Registry {
    spaces: BTreeMap<String, Entry>,
}

fn valid_name(s: &str, slash: bool) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && s.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b"_-.".contains(&b)
                || (slash && b == b'/')
        })
}

fn validate(content: &Content) -> Result<(), String> {
    let ns = &content.namespace;
    if !valid_name(ns, false) || RESERVED.contains(&ns.as_str()) {
        return Err(format!("invalid or reserved namespace '{ns}'"));
    }
    let size: usize = content.assets.iter().map(|a| a.bytes.len()).sum();
    if size > MAX_CONTENT_BYTES {
        return Err("assets exceed 16 MiB".into());
    }

    let mut paths = BTreeSet::new();
    for asset in &content.assets {
        let p = asset.path.as_str();
        let allowed = p == "sounds.json" || ALLOWED.iter().any(|a| p.starts_with(a));
        if !valid_name(p, true) || !allowed {
            return Err(format!("asset path not allowed: '{p}'"));
        }
        if !paths.insert(p.to_string()) {
            return Err(format!("duplicate asset: '{p}'"));
        }
        if p.ends_with(".png") && !asset.bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(format!("'{p}' is not a PNG"));
        }
        if p.ends_with(".json")
            && serde_json::from_slice::<serde_json::Value>(&asset.bytes).is_err()
        {
            return Err(format!("'{p}' is not valid JSON"));
        }
    }

    let mut names = BTreeSet::new();
    for item in &content.items {
        let name = &item.name;
        if !valid_name(name, false) || !names.insert(name) {
            return Err(format!("invalid or duplicate item name '{name}'"));
        }
        let base = item.base.strip_prefix("minecraft:").unwrap_or_default();
        if !valid_name(base, false) {
            return Err(format!("'{name}': base must look like minecraft:paper"));
        }
        if let Kind::Furniture(f) = &item.kind {
            let carpet_ok = f.carpet.as_deref().is_none_or(|c| {
                c.strip_prefix("minecraft:")
                    .is_some_and(|c| c.ends_with("_carpet") && valid_name(c, false))
            });
            if !carpet_ok || f.seat.is_some_and(|s| s > 16) {
                return Err(format!("'{name}': invalid furniture settings"));
            }
        }
        if paths.contains(&format!("models/item/{name}.json"))
            || paths.contains(&format!("items/{name}.json"))
        {
            return Err(format!(
                "'{name}': an asset collides with its generated model"
            ));
        }
        match &item.model {
            Model::Flat(t) | Model::Handheld(t) => {
                if !paths.contains(&format!("textures/{t}.png")) {
                    return Err(format!("'{name}': missing texture textures/{t}.png"));
                }
            }
            Model::Json(json) => {
                let ok =
                    serde_json::from_str::<serde_json::Value>(json).is_ok_and(|v| v.is_object());
                if !ok {
                    return Err(format!("'{name}': model is not a JSON object"));
                }
            }
        }
    }
    Ok(())
}

impl Registry {
    /// Adds or replaces a namespace on behalf of `owner`.
    pub fn register(&mut self, owner: &str, content: Content) -> Result<(), String> {
        validate(&content)?;
        if let Some(existing) = self.spaces.get(&content.namespace)
            && existing.owner != owner
        {
            return Err(format!(
                "namespace '{}' belongs to plugin '{}'",
                content.namespace, existing.owner
            ));
        }
        self.spaces.insert(
            content.namespace.clone(),
            Entry {
                owner: owner.to_string(),
                content,
            },
        );
        Ok(())
    }

    /// Looks up `namespace:name`, returning the owning plugin and the item.
    pub fn item(&self, id: &str) -> Option<(&str, &Item)> {
        let (ns, name) = id.split_once(':')?;
        let entry = self.spaces.get(ns)?;
        let item = entry.content.items.iter().find(|i| i.name == name)?;
        Some((&entry.owner, item))
    }

    pub fn ids(&self) -> impl Iterator<Item = String> + '_ {
        self.spaces.iter().flat_map(|(ns, e)| {
            e.content
                .items
                .iter()
                .map(move |i| format!("{ns}:{}", i.name))
        })
    }

    pub fn contents(&self) -> impl Iterator<Item = &Content> {
        self.spaces.values().map(|e| &e.content)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::protocol::Asset;

    pub(crate) fn sample(ns: &str) -> Content {
        Content {
            namespace: ns.into(),
            items: vec![Item {
                name: "ruby".into(),
                display_name: "Ruby".into(),
                lore: vec![],
                base: "minecraft:paper".into(),
                model: Model::Flat("item/ruby".into()),
                kind: Kind::Item,
            }],
            assets: vec![Asset {
                path: "textures/item/ruby.png".into(),
                bytes: b"\x89PNG\r\n\x1a\nxx".to_vec(),
            }],
        }
    }

    #[test]
    fn namespaces_are_owned() {
        let mut r = Registry::default();
        assert!(r.register("a", sample("gems")).is_ok());
        assert!(r.register("b", sample("gems")).is_err());
        assert!(r.register("b", sample("other")).is_ok());
        assert_eq!(r.ids().collect::<Vec<_>>(), ["gems:ruby", "other:ruby"]);
        assert_eq!(r.item("gems:ruby").map(|x| x.0), Some("a"));
    }

    #[test]
    fn rejects_bad_content() {
        let mut r = Registry::default();
        assert!(r.register("a", sample("minecraft")).is_err());
        let mut escape = sample("x");
        escape.assets[0].path = "textures/../../evil.png".into();
        assert!(r.register("a", escape).is_err());
        let mut missing = sample("x");
        missing.assets.clear();
        assert!(r.register("a", missing).is_err());
    }
}
