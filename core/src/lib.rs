//! NexusBridge core: the content model, registry and resource pack builder.
//! Has no server dependencies, so it is portable and natively testable.

pub mod debounce;
pub mod pack;
pub mod protocol;
pub mod registry;

pub use debounce::Debounce;
pub use protocol::{
    Action, Asset, Content, Furniture, Item, Kind, Model, Reply, Request, Response, UseEvent,
};
pub use registry::Registry;

/// Name other plugins address over IPC.
pub const PLUGIN_NAME: &str = "NexusBridge";
