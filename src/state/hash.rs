//! A hasher for the maps that look things up by hex or by unit (speed
//! only: nothing is ever taken out of them in their order, so the game is
//! the same whatever the hasher). The standard library's is made to stand
//! up to keys chosen to collide, which these are not, and it was a part of
//! a game's time to be seen.
//!
//! Not a port: the C++ had no such maps.

use std::hash::{BuildHasherDefault, Hasher};

/// Fx-like: each word rotated in and multiplied.
#[derive(Clone, Copy, Debug, Default)]
pub struct FastHasher(u64);

impl FastHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    fn write_u16(&mut self, n: u16) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
}

/// A `HashMap` with [`FastHasher`].
pub type FastMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FastHasher>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Hex;

    #[test]
    fn keys_are_found_again_and_differ() {
        let mut map: FastMap<Hex, usize> = FastMap::default();
        for row in 0..60u16 {
            for col in 0..60u16 {
                map.insert(Hex::new(row, col), usize::from(row) * 60 + usize::from(col));
            }
        }
        assert_eq!(map.len(), 3600);
        assert_eq!(map.get(&Hex::new(17, 42)), Some(&(17 * 60 + 42)));
        assert_eq!(map.get(&Hex::new(60, 0)), None);
    }
}
