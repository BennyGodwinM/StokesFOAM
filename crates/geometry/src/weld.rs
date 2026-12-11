//! Vertex welding: maps bit-identical vertex positions to one index, numbering them in order of
//! first appearance. A small open-addressing table keyed by the vertex's own bits (instead of a
//! `HashMap<[u32; 3], u32>` with SipHash) — a few times faster, and the importer's hot loop
//! (three lookups per triangle).

const EMPTY: u32 = u32::MAX;

fn bits(v: [f32; 3]) -> [u32; 3] {
    [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]
}

/// A well-mixed 64-bit hash of a vertex's bit pattern (the mantissa low bits of float data are
/// often all zero, so a plain multiply-xor hash would cluster).
fn hash(v: [f32; 3]) -> u64 {
    let [x, y, z] = bits(v);
    let a = u64::from(x) | (u64::from(y) << 32);
    let mut h =
        a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(z).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 32;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^ (h >> 32)
}

/// Index of each distinct vertex position, by first appearance. The vertices themselves live in
/// the caller's `Vec` (the table stores only indices into it).
pub(crate) struct WeldTable {
    slots: Vec<u32>,
    mask: usize,
}

impl WeldTable {
    /// A table sized for `expected` distinct vertices (it still grows if more arrive).
    pub(crate) fn with_capacity(expected: usize) -> Self {
        let slots = (expected.max(8) * 2).next_power_of_two();
        Self {
            slots: vec![EMPTY; slots],
            mask: slots - 1,
        }
    }

    /// The index of `v` in `vertices`, appending it first if no bit-identical position is there.
    pub(crate) fn index_of(&mut self, vertices: &mut Vec<[f32; 3]>, v: [f32; 3]) -> u32 {
        let key = bits(v);
        let mut slot = hash(v) as usize & self.mask;
        loop {
            let found = self.slots[slot];
            if found == EMPTY {
                let index = vertices.len() as u32;
                vertices.push(v);
                self.slots[slot] = index;
                if vertices.len() * 2 > self.slots.len() {
                    self.grow(vertices);
                }
                return index;
            }
            if bits(vertices[found as usize]) == key {
                return found;
            }
            slot = (slot + 1) & self.mask;
        }
    }

    fn grow(&mut self, vertices: &[[f32; 3]]) {
        let slots = self.slots.len() * 2;
        self.slots = vec![EMPTY; slots];
        self.mask = slots - 1;
        for (index, v) in vertices.iter().enumerate() {
            let mut slot = hash(*v) as usize & self.mask;
            while self.slots[slot] != EMPTY {
                slot = (slot + 1) & self.mask;
            }
            self.slots[slot] = index as u32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// The table numbers vertices exactly as the `HashMap` it replaced did, on data with many
    /// repeats, signed zeros and values that differ only in their last mantissa bit.
    #[test]
    fn test_matches_a_hashmap_reference_including_growth() {
        let mut state = 0x1234_5678_9abc_def0_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let pool: Vec<[f32; 3]> = (0..3000)
            .map(|i| match i % 7 {
                0 => [0.0, -0.0, 1.0],
                1 => [f32::from_bits(0x3f80_0001), 1.0, 1.0],
                _ => [
                    (next() % 50) as f32 * 0.5,
                    (next() % 50) as f32 * 0.25,
                    (next() % 50) as f32,
                ],
            })
            .collect();

        let mut table = WeldTable::with_capacity(4); // forces several growths
        let mut vertices = Vec::new();
        let mut reference: HashMap<[u32; 3], u32> = HashMap::new();
        let mut reference_vertices: Vec<[f32; 3]> = Vec::new();
        for _ in 0..20_000 {
            let v = pool[(next() % pool.len() as u64) as usize];
            let got = table.index_of(&mut vertices, v);
            let key = bits(v);
            let expected = *reference.entry(key).or_insert_with(|| {
                reference_vertices.push(v);
                reference_vertices.len() as u32 - 1
            });
            assert_eq!(got, expected);
        }
        assert_eq!(vertices.len(), reference_vertices.len());
        for (a, b) in vertices.iter().zip(&reference_vertices) {
            assert_eq!(bits(*a), bits(*b));
        }
    }
}
