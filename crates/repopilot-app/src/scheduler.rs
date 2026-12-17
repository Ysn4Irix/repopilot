use std::collections::HashMap;

/// Rejects stale delayed responses using a monotonically increasing generation per source.
#[derive(Debug, Default)]
pub struct GenerationGate {
    current: HashMap<String, u64>,
}

impl GenerationGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn next_generation(&mut self, source_key: &str) -> u64 {
        let entry = self.current.entry(source_key.to_owned()).or_insert(0);
        *entry += 1;
        *entry
    }

    pub fn accept_if_current(&self, source_key: &str, generation: u64) -> bool {
        self.current
            .get(source_key)
            .is_some_and(|&latest| generation >= latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discards_delayed_older_generation() {
        let mut gate = GenerationGate::new();
        let g1 = gate.next_generation("acme/api");
        let g2 = gate.next_generation("acme/api");
        assert!(!gate.accept_if_current("acme/api", g1));
        assert!(gate.accept_if_current("acme/api", g2));
    }
}
