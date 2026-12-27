<p align="center"><img src="assets/icon.png" width="160" alt="NexusRedstone icon"></p>

# NexusRedstone
**by NexusStudios.** New redstone components for vanilla clients, built on NexusBridge.

## Listing description
**Short:** Logic gates, batteries and wireless redstone for vanilla Minecraft clients.

**Full:** NexusRedstone adds compact components that work with vanilla redstone dust, repeaters and levers.
Build logic without sprawling torch circuits, send signals wirelessly on 16 channels, and store power for later.
No client mods: players only accept a resource pack.

Includes AND, OR, NOT, XOR, NAND and NOR gates, a Redstone Battery, Wireless Transmitter and Receiver,
Redstone Clock, Toggle Latch, Signal Delayer and Player Sensor.

Requires NexusBridge 0.3.1 on a Pumpkin server (tested on the 26.4.1 nightly, December 2026).

## Using the pieces
Get them from `/nexusmenu`. A piece faces the way you look when you place it: the arrow is the output.
Inputs have blue markers. Right click with an empty hand to change a setting, sneak right click to go back.

| Piece | Behaviour | Settings |
|---|---|---|
| AND, OR, XOR, NAND, NOR | Two inputs, on the left and right | none |
| NOT | Inverts the input behind it | none |
| Battery | Charges from behind, then supplies for as long as it charged | capacity 10, 30, 60, 300 s |
| Transmitter, Receiver | Any powered transmitter turns on every receiver on its channel | channel 1 to 16 |
| Clock | Pulses; power it from behind to pause | 1 to 32 s per pulse |
| Toggle Latch | Each new input pulse flips the output | none |
| Delayer | Repeats its input later | 1, 2, 4, 8 s |
| Player Sensor | On while a player is nearby | 3, 5, 8, 12 blocks |

## Good to know
- Feed inputs with dust, a repeater, lever, button, redstone block or another piece. A solid block that is
  only powered indirectly is not detected.
- Any powered dust touching an input side counts, even dust running past. Leave a gap.
- Pieces are real blocks (glass when off, an observer when on) under a custom skin.
  Don't push them with pistons.
- Wireless works between loaded chunks. Each step takes one redstone tick.
- There are no crafting recipes yet.

## Build
    rustup target add wasm32-unknown-unknown
    cargo build --release

The NexusBridge SDK is included in `core/` and `sdk/`.
