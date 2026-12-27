//! SDK for plugins that add content through NexusBridge.
//!
//! Declare `dependencies: vec!["NexusBridge".into()]` in your metadata,
//! register in `on_load`, and forward `handle_ipc_message` to [`handle`].

pub use nexusbridge_core::{
    Action, Asset, Content, Debounce, Furniture, Item, Kind, Model, PLUGIN_NAME, Reply, UseEvent,
};
use nexusbridge_core::{Request, Response, protocol};
use pumpkin_plugin_api::host::ipc;

/// Fluent builder for one namespace of content.
pub struct Pack(Content);

impl Pack {
    pub fn new(namespace: &str) -> Self {
        Self(Content {
            namespace: namespace.into(),
            items: vec![],
            assets: vec![],
        })
    }

    /// Adds `textures/<path>.png`, e.g. `item/ruby`.
    pub fn texture(self, path: &str, png: &[u8]) -> Self {
        self.asset(&format!("textures/{path}.png"), png)
    }

    /// Adds any file under `assets/<namespace>/`.
    pub fn asset(mut self, path: &str, bytes: &[u8]) -> Self {
        self.0.assets.push(Asset {
            path: path.into(),
            bytes: bytes.to_vec(),
        });
        self
    }

    pub fn item(mut self, name: &str, display_name: &str, base: &str, model: Model) -> Self {
        self.push(name, display_name, base, model, Kind::Item);
        self
    }

    pub fn furniture(self, name: &str, display_name: &str, model: Model) -> Self {
        self.furniture_with(name, display_name, model, Furniture::default())
    }

    /// Furniture that can seat, glow, hang on walls or lie flat.
    pub fn furniture_with(
        mut self,
        name: &str,
        display_name: &str,
        model: Model,
        options: Furniture,
    ) -> Self {
        self.push(
            name,
            display_name,
            "minecraft:paper",
            model,
            Kind::Furniture(options),
        );
        self
    }

    fn push(&mut self, name: &str, display: &str, base: &str, model: Model, kind: Kind) {
        self.0.items.push(Item {
            name: name.into(),
            display_name: display.into(),
            lore: vec![],
            base: base.into(),
            model,
            kind,
        });
    }

    pub async fn register(self) -> Result<(), String> {
        send(&Request::Register(self.0)).await
    }
}

/// Gives a registered item to an online player.
/// Don't call this from inside a [`handle`] callback.
pub async fn give(player: &str, id: &str, count: u8) -> Result<(), String> {
    send(&Request::Give {
        player: player.into(),
        id: id.into(),
        count,
    })
    .await
}

async fn send(request: &Request) -> Result<(), String> {
    let bytes = protocol::encode(request)?;
    let reply = ipc::send_ipc_message(PLUGIN_NAME.to_string(), bytes)
        .await
        .map_err(|()| "IPC is unavailable".to_string())??;
    match protocol::decode(&reply)? {
        Response::Ok => Ok(()),
        Response::Err(why) => Err(why),
    }
}

/// Call from `Plugin::handle_ipc_message`.
pub fn handle(
    sender: &str,
    message: &[u8],
    on_use: impl FnOnce(UseEvent) -> Reply,
) -> Result<Vec<u8>, String> {
    if sender != PLUGIN_NAME {
        return Err("only NexusBridge may send use events".into());
    }
    protocol::encode(&on_use(protocol::decode(message)?))
}
