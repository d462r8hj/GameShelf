//! A small content hash for save files (FNV-1a, 64 bit). Saves are at most a
//! few hundred kilobytes, and the hash only has to tell "changed" from "same".

use std::path::Path;

pub fn fnv1a(data: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn file_hash(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|data| fnv1a(&data))
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_values() {
        assert_eq!(super::fnv1a(b""), "cbf29ce484222325");
        assert_eq!(super::fnv1a(b"a"), "af63dc4c8601ec8c");
    }
}
