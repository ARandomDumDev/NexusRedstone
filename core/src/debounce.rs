//! One right click can reach the server as two packets (use-on-block, then
//! use-item), and Pumpkin raises an interact event for each.

use std::collections::BTreeMap;

/// Longer than the gap between the two packets, shorter than the 200 ms
/// between repeats when a player holds the button.
const WINDOW_NS: u64 = 150_000_000;

#[derive(Default)]
pub struct Debounce(BTreeMap<String, u64>);

impl Debounce {
    /// Remember that `key` was just handled.
    pub fn mark(&mut self, key: &str, now_ns: u64) {
        self.0.insert(key.to_string(), now_ns);
    }

    pub fn is_repeat(&self, key: &str, now_ns: u64) -> bool {
        self.0
            .get(key)
            .is_some_and(|&then| now_ns.saturating_sub(then) < WINDOW_NS)
    }
}

#[cfg(test)]
mod tests {
    use super::Debounce;

    #[test]
    fn second_packet_is_ignored_but_held_button_repeats() {
        let mut d = Debounce::default();
        assert!(!d.is_repeat("kane", 0));
        d.mark("kane", 0);
        assert!(d.is_repeat("kane", 1_000_000));
        assert!(!d.is_repeat("alex", 1_000_000));
        assert!(!d.is_repeat("kane", 200_000_000));
    }
}
