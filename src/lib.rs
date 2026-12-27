mod content;
mod fs;
mod logic;
mod redstone;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pumpkin_plugin_api::{
    Context, DisplayEntity, EventHandler, EventPriority, EventRef, ItemDisplayEntity, ItemStack,
    Plugin, PluginId, PluginMetadata, Server, TextComponent,
    events::{BlockBreakEvent, PlayerInteractEvent},
    host::{
        common::{BlockPos, GameMode, NbtTag},
        entity_types::EntityType,
        event::InteractAction,
        player::Player,
        uuid::{self, Uuid},
        world::World,
    },
    permissions, scheduler,
};
use serde::{Deserialize, Serialize};
use tracing::error;

use logic::{Inputs, Memory, Piece};
use nexusbridge_sdk::Debounce;
use redstone::Dir;
use wasip3::clocks::monotonic_clock;

const FILE: &str = "redstone.json";
/// Full block and sky light, so skins are not dark inside their block.
const FULL_BRIGHT: i32 = (15 << 20) | (15 << 4);

#[derive(Serialize, Deserialize, Clone)]
struct Node {
    world: String,
    x: i32,
    y: i32,
    z: i32,
    name: String,
    forward: Dir,
    on: bool,
    memory: Memory,
    display: (u64, u64),
}

impl Node {
    fn pos(&self) -> BlockPos {
        BlockPos {
            x: self.x,
            y: self.y,
            z: self.z,
        }
    }
}

type Nodes = BTreeMap<String, Node>;

#[derive(Default)]
struct State {
    nodes: Mutex<Nodes>,
    steps: Mutex<u32>,
    clicks: Mutex<Debounce>,
}

// Never held across an await.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(world: &str, p: BlockPos) -> String {
    format!("{world}|{}|{}|{}", p.x, p.y, p.z)
}

async fn save(state: &State) {
    let json = serde_json::to_vec(&*lock(&state.nodes)).unwrap_or_default();
    if let Err(why) = fs::write(FILE, json).await {
        error!("{why}");
    }
}

/// The skin for a piece: `redstone:<name>`, or `_on` when powered.
async fn skin(name: &str, on: bool) -> ItemStack {
    let stack = ItemStack::new("minecraft:paper", 1);
    let suffix = if on { "_on" } else { "" };
    stack
        .set_item_model(Some(format!("redstone:{name}{suffix}")))
        .await;
    stack
}

fn display_of(world: &World, node: &Node) -> Option<ItemDisplayEntity> {
    let (high, low) = node.display;
    ItemDisplayEntity::from_entity(&world.get_entity_by_uuid(Uuid { high, low })?)
}

async fn place(state: &State, player: &Player, pos: BlockPos, name: &str) -> bool {
    let world = player.get_world();
    if !world.get_block(pos).is_air {
        return false;
    }
    let forward = Dir::from_yaw(player.get_yaw());
    redstone::set_carrier(&world, pos, forward, false).await;
    let id = uuid::generate();
    let at = (
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    );
    let entity = world
        .spawn_entity_with_uuid(EntityType::ItemDisplay, at, id, forward.yaw(), 0.0)
        .await;
    let Some(display) = entity.as_ref().and_then(ItemDisplayEntity::from_entity) else {
        error!("Could not spawn a display for {name}");
        return false;
    };
    display.set_item(Some(skin(name, false).await)).await;
    if let Some(entity) = &entity
        && let Some(base) = DisplayEntity::from_entity(entity)
    {
        base.set_brightness(FULL_BRIGHT);
    }
    let world_id = world.get_id();
    let node = Node {
        world: world_id.clone(),
        x: pos.x,
        y: pos.y,
        z: pos.z,
        name: name.into(),
        forward,
        on: false,
        memory: Memory::default(),
        display: (id.high, id.low),
    };
    // Replace a stale record, for example after an explosion.
    let old = lock(&state.nodes).insert(key(&world_id, pos), node);
    if let Some(old) = old
        && let Some(display) = display_of(&world, &old)
    {
        display.get_entity().remove();
    }
    save(state).await;
    true
}

struct Interact(Arc<State>);
impl EventHandler<PlayerInteractEvent> for Interact {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerInteractEvent>) {
        let Ok(mut data) = event.get() else { return };
        if data.cancelled || data.action != InteractAction::RightClickBlock {
            return;
        }
        let (Some(clicked), Some(face)) = (data.clicked_pos, data.clicked_face) else {
            return;
        };
        let who = data.player.get_name();
        if lock(&self.0.clicks).is_repeat(&who, monotonic_clock::now()) {
            data.cancelled = true;
            let _ = event.set(data);
            return;
        }
        let player = &data.player;
        let held = player.get_item_in_hand(data.hand);
        let empty = match &held {
            Some(s) => matches!(s.get_registry_key().await.as_str(), "air" | "minecraft:air"),
            None => true,
        };

        if empty {
            // Right click a piece to change its setting; sneak to go back.
            let at = key(&player.get_world().get_id(), clicked);
            let sneaking = player.as_entity().is_sneaking();
            let message = lock(&self.0.nodes).get_mut(&at).and_then(|node| {
                let piece = Piece::from_name(&node.name)?;
                let count = piece.settings().len();
                if count > 0 {
                    let step = if sneaking { count - 1 } else { 1 };
                    node.memory.setting = (node.memory.setting + step) % count;
                }
                Some(piece.describe(&node.memory))
            });
            let Some(message) = message else { return };
            player.send_system_message(TextComponent::text(&message), true);
            save(&self.0).await;
        } else {
            let Some(stack) = held else { return };
            let Some(tree) = stack
                .get_custom_data("nexusbridge".into(), "id".into())
                .await
            else {
                return;
            };
            let Some(NbtTag::StringTag(id)) = tree.tags.get(tree.root as usize) else {
                return;
            };
            let Some(name) = id.strip_prefix("redstone:") else {
                return;
            };
            if Piece::from_name(name).is_none() {
                return;
            }
            let pos = redstone_neighbour(clicked, face);
            if place(&self.0, player, pos, name).await
                && player.get_gamemode() != GameMode::Creative
            {
                let left = stack.get_count().await.saturating_sub(1);
                stack.set_count(left).await;
                let rest = (left > 0).then_some(stack);
                player
                    .get_inventory()
                    .set_item_in_hand(data.hand, rest)
                    .await;
            }
        }
        lock(&self.0.clicks).mark(&who, monotonic_clock::now());
        data.cancelled = true;
        let _ = event.set(data);
    }
}

fn redstone_neighbour(
    p: BlockPos,
    face: pumpkin_plugin_api::host::world::BlockDirection,
) -> BlockPos {
    use pumpkin_plugin_api::host::world::BlockDirection as D;
    match face {
        D::Down => BlockPos { y: p.y - 1, ..p },
        D::Up => BlockPos { y: p.y + 1, ..p },
        D::North => Dir::North.from(p),
        D::South => Dir::South.from(p),
        D::West => Dir::West.from(p),
        D::East => Dir::East.from(p),
    }
}

struct Break(Arc<State>);
impl EventHandler<BlockBreakEvent> for Break {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockBreakEvent>) {
        let Ok(mut data) = event.get() else { return };
        if data.cancelled {
            return;
        }
        let world = &data.target_world;
        let pos = data.block_pos;
        let Some(node) = lock(&self.0.nodes).remove(&key(&world.get_id(), pos)) else {
            return;
        };
        if let Some(display) = display_of(world, &node) {
            display.get_entity().remove();
        }
        // Clear with neighbour updates so wires lose power.
        redstone::set_carrier(world, pos, node.forward, false).await;
        if let Some(air) = pumpkin_plugin_api::host::world::get_block_by_name("air") {
            let flags = pumpkin_plugin_api::host::world::BlockFlags::NOTIFY_NEIGHBORS
                | pumpkin_plugin_api::host::world::BlockFlags::NOTIFY_LISTENERS;
            world
                .set_block_state(pos, air.default_state_id, flags)
                .await;
        }
        if let Some(player) = &data.player
            && player.get_gamemode() != GameMode::Creative
        {
            let stack = item_for(&node.name).await;
            player.get_inventory().give_item(stack, true).await;
        }
        save(&self.0).await;
        data.cancelled = true;
        let _ = event.set(data);
    }
}

/// Matches what NexusBridge hands out, so returned pieces stack with new ones.
async fn item_for(name: &str) -> ItemStack {
    let stack = skin(name, false).await;
    let title = content::title(name);
    stack
        .set_custom_name(Some(TextComponent::text(title).italic(false)))
        .await;
    let id = format!("redstone:{name}");
    let tag = pumpkin_plugin_api::host::common::NbtTree {
        root: 0,
        tags: vec![NbtTag::StringTag(id)],
    };
    stack
        .set_custom_data("nexusbridge".into(), "id".into(), tag)
        .await;
    stack
}

/// One redstone tick: read every input, then apply every output.
async fn tick(state: &State, server: &Server) {
    let step = {
        let mut steps = lock(&state.steps);
        *steps = steps.wrapping_add(1);
        *steps
    };
    let worlds = server.get_all_worlds();
    let snapshot: Vec<(String, Node)> = lock(&state.nodes)
        .iter()
        .map(|(k, n)| (k.clone(), n.clone()))
        .collect();

    let mut ready = Vec::new();
    let mut radio = BTreeSet::new();
    let mut gone = Vec::new();
    for (at, node) in snapshot {
        let Some(world) = worlds.iter().find(|w| w.get_id() == node.world) else {
            continue;
        };
        if !world.is_chunk_loaded(node.x >> 4, node.z >> 4) {
            continue;
        }
        // Pistons, explosions or commands may have removed the block.
        if !matches!(
            redstone::block_name(world, node.pos()).0.as_str(),
            "glass" | "observer"
        ) {
            gone.push((at, node));
            continue;
        }
        let Some(piece) = Piece::from_name(&node.name) else {
            continue;
        };
        let read = |dir| redstone::powered_from(world, node.pos(), dir);
        let inputs = Inputs {
            back: read(node.forward.turn(2)),
            left: read(node.forward.turn(3)),
            right: read(node.forward.turn(1)),
            radio: false,
            player_near: piece == Piece::Sensor && player_near(server, &node, piece),
        };
        if piece == Piece::Transmitter && inputs.back {
            radio.insert(piece.value(&node.memory));
        }
        ready.push((at, node, world, piece, inputs));
    }

    for (at, mut node, world, piece, mut inputs) in ready {
        inputs.radio = radio.contains(&piece.value(&node.memory));
        let powered = piece.step(&mut node.memory, inputs);
        // A transmitter has no output, but still lights up while sending.
        let lit = if piece == Piece::Transmitter {
            inputs.back
        } else {
            powered
        };
        if lit != node.on {
            node.on = lit;
            if piece != Piece::Transmitter {
                redstone::set_carrier(world, node.pos(), node.forward, powered).await;
            }
            if let Some(display) = display_of(world, &node) {
                display.set_item(Some(skin(&node.name, lit).await)).await;
            }
        }
        lock(&state.nodes).insert(at, node);
    }

    for (at, node) in &gone {
        lock(&state.nodes).remove(at);
        if let Some(world) = worlds.iter().find(|w| w.get_id() == node.world)
            && let Some(display) = display_of(world, node)
        {
            display.get_entity().remove();
        }
    }
    // Battery charge and timers are saved every five seconds.
    if !gone.is_empty() || (step % 50 == 0 && !lock(&state.nodes).is_empty()) {
        save(state).await;
    }
}

fn player_near(server: &Server, node: &Node, piece: Piece) -> bool {
    let range = f64::from(piece.value(&node.memory));
    let (x, y, z) = (
        f64::from(node.x) + 0.5,
        f64::from(node.y) + 0.5,
        f64::from(node.z) + 0.5,
    );
    server.get_all_players().iter().any(|p| {
        let (px, py, pz) = p.get_position();
        p.get_world().get_id() == node.world
            && (px - x).powi(2) + (py - y).powi(2) + (pz - z).powi(2) <= range * range
    })
}

struct NexusRedstone(Arc<State>);

impl Plugin for NexusRedstone {
    fn new() -> Self {
        Self(Arc::default())
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "NexusRedstone".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["NexusStudios".into()],
            description: "Logic gates, batteries and wireless redstone".into(),
            dependencies: vec!["NexusBridge".into()],
            permissions: vec![permissions::FS_WRITE_DATA.into()],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        content::content().register().await?;
        if let Some(json) = fs::read(FILE).await? {
            *lock(&self.0.nodes) = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        }
        context.register_event_handler::<PlayerInteractEvent, _>(
            Interact(self.0.clone()),
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<BlockBreakEvent, _>(
            Break(self.0.clone()),
            EventPriority::Normal,
            true,
        );
        let state = self.0.clone();
        scheduler::schedule_repeating_task(20, 2, move |server| {
            let state = state.clone();
            async move { tick(&state, &server).await }
        });
        Ok(())
    }

    // NexusBridge asks what using an item does; placement is handled above.
    async fn handle_ipc_message(
        &self,
        sender: PluginId,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        nexusbridge_sdk::handle(&sender, &message, |_| nexusbridge_sdk::Reply::default())
    }
}

pumpkin_plugin_api::register_plugin!(NexusRedstone);
