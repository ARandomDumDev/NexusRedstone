//! The wire format between content plugins and NexusBridge.
//! Every message is one version byte followed by postcard data.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const PROTOCOL_VERSION: u8 = 2;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Content {
    /// Your namespace. The first plugin to claim it owns it.
    pub namespace: String,
    pub items: Vec<Item>,
    pub assets: Vec<Asset>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub display_name: String,
    pub lore: Vec<String>,
    /// The vanilla item that carries this content, e.g. `minecraft:iron_sword`.
    pub base: String,
    pub model: Model,
    pub kind: Kind,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Model {
    /// A flat icon from a texture such as `item/ruby`.
    Flat(String),
    /// Like `Flat`, but held like a tool.
    Handheld(String),
    /// Your own model JSON (3D furniture, blocks and so on).
    Json(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Kind {
    Item,
    /// Placeable in the world.
    Furniture(Furniture),
}

/// How a piece of furniture behaves. Its front is the model's north face.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Furniture {
    /// Right click with an empty hand to sit at this height, in model pixels (0-16).
    pub seat: Option<u8>,
    /// Gives off light (a vanilla light block in the space above).
    pub light: bool,
    /// Hangs on the side of a block.
    pub wall: bool,
    /// Place this carpet instead of a barrier, for flat walk-over pieces.
    pub carpet: Option<String>,
}

/// A raw file, relative to `assets/<namespace>/`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Asset {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    Register(Content),
    Give {
        player: String,
        id: String,
        count: u8,
    },
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Response {
    Ok,
    Err(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Action {
    LeftClick,
    RightClick,
}

/// Sent to the owning plugin when a player uses one of its items.
#[derive(Serialize, Deserialize, Debug)]
pub struct UseEvent {
    pub player: String,
    pub id: String,
    pub action: Action,
}

/// The owner's answer. Effects go here so handlers never call back into NexusBridge.
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Reply {
    /// Stop the vanilla action.
    pub cancel: bool,
    /// Chat message to show the player.
    pub message: Option<String>,
}

pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let body = postcard::to_allocvec(value).map_err(|e| e.to_string())?;
    let mut out = vec![PROTOCOL_VERSION];
    out.extend(body);
    Ok(out)
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    match bytes.split_first() {
        Some((&PROTOCOL_VERSION, body)) => postcard::from_bytes(body).map_err(|e| e.to_string()),
        Some((v, _)) => Err(format!("unsupported NexusBridge protocol version {v}")),
        None => Err("empty message".into()),
    }
}
