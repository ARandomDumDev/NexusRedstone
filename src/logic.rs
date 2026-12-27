//! What each piece does, with no server calls, so it can be tested natively.

use serde::{Deserialize, Serialize};

/// One step is two game ticks, the length of a vanilla redstone tick.
pub const STEPS_PER_SECOND: u32 = 10;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Battery,
    And,
    Or,
    Not,
    Xor,
    Nand,
    Nor,
    Transmitter,
    Receiver,
    Clock,
    Toggle,
    Delay,
    Sensor,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Memory {
    /// Index into `Piece::settings`.
    pub setting: usize,
    /// Battery charge or clock position, in steps.
    pub counter: u32,
    pub latched: bool,
    pub last_input: bool,
    pub line: Vec<bool>,
}

/// What a piece can sense in one step.
#[derive(Clone, Copy, Default)]
pub struct Inputs {
    pub back: bool,
    pub left: bool,
    pub right: bool,
    /// A transmitter on this receiver's channel is powered.
    pub radio: bool,
    pub player_near: bool,
}

impl Piece {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "battery" => Self::Battery,
            "and_gate" => Self::And,
            "or_gate" => Self::Or,
            "not_gate" => Self::Not,
            "xor_gate" => Self::Xor,
            "nand_gate" => Self::Nand,
            "nor_gate" => Self::Nor,
            "transmitter" => Self::Transmitter,
            "receiver" => Self::Receiver,
            "clock" => Self::Clock,
            "toggle" => Self::Toggle,
            "delay" => Self::Delay,
            "sensor" => Self::Sensor,
            _ => return None,
        })
    }

    /// The values a right click cycles through.
    pub fn settings(self) -> &'static [u32] {
        match self {
            Self::Battery => &[10, 30, 60, 300],
            Self::Transmitter | Self::Receiver => {
                &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
            }
            Self::Clock => &[1, 2, 4, 8, 16, 32],
            Self::Delay => &[1, 2, 4, 8],
            Self::Sensor => &[3, 5, 8, 12],
            _ => &[],
        }
    }

    pub fn value(self, m: &Memory) -> u32 {
        self.settings().get(m.setting).copied().unwrap_or(0)
    }

    pub fn describe(self, m: &Memory) -> String {
        let v = self.value(m);
        match self {
            Self::Battery => format!("Battery: {}s stored of {v}s", m.counter / STEPS_PER_SECOND),
            Self::Transmitter | Self::Receiver => format!("Channel {v}"),
            Self::Clock => format!("Clock: one pulse every {v}s"),
            Self::Delay => format!("Delay: {v}s"),
            Self::Sensor => format!("Sensor range: {v} blocks"),
            _ => "This gate has no settings".into(),
        }
    }

    /// Advances one step and returns whether the output is powered.
    pub fn step(self, m: &mut Memory, i: Inputs) -> bool {
        let rising = i.back && !m.last_input;
        m.last_input = i.back;
        match self {
            Self::And => i.left && i.right,
            Self::Or => i.left || i.right,
            Self::Not => !i.back,
            Self::Xor => i.left != i.right,
            Self::Nand => !(i.left && i.right),
            Self::Nor => !(i.left || i.right),
            Self::Transmitter => false,
            Self::Receiver => i.radio,
            Self::Sensor => i.player_near,
            Self::Toggle => {
                m.latched ^= rising;
                m.latched
            }
            Self::Battery => {
                let capacity = self.value(m) * STEPS_PER_SECOND;
                if i.back {
                    m.counter = (m.counter + 1).min(capacity);
                    false
                } else {
                    let powered = m.counter > 0;
                    m.counter = m.counter.saturating_sub(1).min(capacity);
                    powered
                }
            }
            Self::Clock => {
                // Power at the back pauses the clock.
                if i.back {
                    m.counter = 0;
                    return false;
                }
                let period = self.value(m) * STEPS_PER_SECOND;
                let powered = m.counter % period >= period / 2;
                m.counter = (m.counter + 1) % period;
                powered
            }
            Self::Delay => {
                let length = (self.value(m) * STEPS_PER_SECOND) as usize;
                m.line.resize(length, false);
                let out = m.line.first().copied().unwrap_or(false);
                m.line.rotate_left(1);
                if let Some(last) = m.line.last_mut() {
                    *last = i.back;
                }
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: Piece, m: &mut Memory, back: &[bool]) -> Vec<bool> {
        back.iter()
            .map(|&back| {
                p.step(
                    m,
                    Inputs {
                        back,
                        ..Inputs::default()
                    },
                )
            })
            .collect()
    }

    #[test]
    fn gates() {
        let table = [
            (Piece::And, [false, false, false, true]),
            (Piece::Or, [false, true, true, true]),
            (Piece::Xor, [false, true, true, false]),
            (Piece::Nand, [true, true, true, false]),
            (Piece::Nor, [true, false, false, false]),
        ];
        for (gate, expected) in table {
            for (n, want) in expected.into_iter().enumerate() {
                let inputs = Inputs {
                    left: n & 1 != 0,
                    right: n & 2 != 0,
                    ..Inputs::default()
                };
                assert_eq!(
                    gate.step(&mut Memory::default(), inputs),
                    want,
                    "{gate:?} {n}"
                );
            }
        }
    }

    #[test]
    fn stateful_pieces() {
        let mut m = Memory::default();
        assert_eq!(
            run(Piece::Toggle, &mut m, &[true, true, false, true]),
            [true, true, true, false]
        );
        let mut m = Memory::default();
        assert_eq!(
            run(Piece::Battery, &mut m, &[true, true, false, false, false]),
            [false, false, true, true, false]
        );
        let mut m = Memory::default();
        let mut input = vec![true];
        input.resize(12, false);
        assert_eq!(
            run(Piece::Delay, &mut m, &input).iter().position(|&b| b),
            Some(10)
        );
        let mut m = Memory::default();
        let out = run(Piece::Clock, &mut m, &[false; 20]);
        assert_eq!(out.iter().filter(|&&b| b).count(), 10);
    }
}
