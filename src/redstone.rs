//! Reading vanilla redstone around a block, and driving an output from it.
//!
//! An unpowered piece is glass, which neither conducts nor reacts. A powered
//! piece is a powered observer, which emits from exactly one face.

use pumpkin_plugin_api::{
    BlockTypeExt,
    host::{
        common::BlockPos,
        world::{
            Block, BlockFlags, World, block_state_to_info, get_block_properties,
            get_state_ids_for_block_id,
        },
    },
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Dir {
    South,
    West,
    North,
    East,
}

impl Dir {
    const ALL: [Self; 4] = [Self::South, Self::West, Self::North, Self::East];

    /// The horizontal direction closest to a player's yaw.
    pub fn from_yaw(yaw: f32) -> Self {
        Self::ALL[(yaw / 90.0).round().rem_euclid(4.0) as usize]
    }

    pub fn turn(self, quarters: usize) -> Self {
        Self::ALL[(self as usize + quarters) % 4]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::South => "south",
            Self::West => "west",
            Self::North => "north",
            Self::East => "east",
        }
    }

    pub fn yaw(self) -> f32 {
        self as u8 as f32 * 90.0
    }

    pub fn from(self, p: BlockPos) -> BlockPos {
        let (x, z) = match self {
            Self::South => (0, 1),
            Self::West => (-1, 0),
            Self::North => (0, -1),
            Self::East => (1, 0),
        };
        BlockPos {
            x: p.x + x,
            y: p.y,
            z: p.z + z,
        }
    }
}

pub fn block_name(world: &World, pos: BlockPos) -> (String, Vec<(String, String)>) {
    match block_state_to_info(world.get_block_state_id(pos)) {
        Some(info) => (
            info.name.trim_start_matches("minecraft:").to_string(),
            info.properties,
        ),
        None => (String::new(), Vec::new()),
    }
}

/// Is the block on side `dir` of `pos` sending power our way?
pub fn powered_from(world: &World, pos: BlockPos, dir: Dir) -> bool {
    let (name, properties) = block_name(world, dir.from(pos));
    let get = |key: &str| properties.iter().find(|p| p.0 == key).map(|p| p.1.as_str());
    let on = |key: &str| get(key) == Some("true");
    let level = |key: &str| get(key).is_some_and(|v| v != "0");
    match name.as_str() {
        "redstone_wire" | "target" | "daylight_detector" => level("power"),
        "redstone_block" => true,
        "redstone_torch" | "redstone_wall_torch" => on("lit"),
        // These only emit away from the side their `facing` points to.
        "repeater" | "comparator" | "observer" => {
            on("powered") && get("facing") == Some(dir.name())
        }
        "lever" => on("powered"),
        n if n.ends_with("_button") => on("powered"),
        n if n.ends_with("_pressure_plate") => on("powered") || level("power"),
        _ => false,
    }
}

/// The observer state whose output points `forward`.
pub fn powered_state(forward: Dir) -> Option<u16> {
    let observer = Block::of("observer")?;
    let back = forward.turn(2).name();
    get_state_ids_for_block_id(observer.id)
        .into_iter()
        .find(|&id| {
            let p = get_block_properties(id);
            p.iter().any(|(k, v)| k == "facing" && v == back)
                && p.iter().any(|(k, v)| k == "powered" && v == "true")
        })
}

pub async fn set_carrier(world: &World, pos: BlockPos, forward: Dir, powered: bool) {
    let state = if powered {
        powered_state(forward)
    } else {
        Block::of("glass").map(|b| b.default_state_id)
    };
    if let Some(state) = state {
        // Skipping the added callback stops the observer switching itself off.
        let flags = BlockFlags::NOTIFY_NEIGHBORS
            | BlockFlags::NOTIFY_LISTENERS
            | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK;
        world.set_block_state(pos, state, flags).await;
    }
}
