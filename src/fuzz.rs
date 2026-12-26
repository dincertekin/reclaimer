//! Test helper: damages known-good files at random, so tests can check that
//! parsers return errors on corrupt data instead of panicking.
//!
//! The seed is fixed, so a failure always reproduces. `cargo test` runs a few
//! rounds; for a longer search, run in debug mode (it catches overflows):
//!
//! ```bash
//! FUZZ_N=5000 cargo test never_panic
//! ```

/// How many damaged copies to try: `FUZZ_N`, or `default`.
pub fn rounds(default: u32) -> u32 {
    std::env::var("FUZZ_N")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(default)
}

/// xorshift64: tiny, deterministic, and good enough for picking bytes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// Damages up to 16 bytes, three out of four within the first `hot` bytes,
    /// where the headers and tables a parser trusts usually are.
    pub fn damage(&mut self, bytes: &mut [u8], hot: usize) {
        if bytes.is_empty() {
            return;
        }
        let hot = hot.clamp(1, bytes.len());
        for _ in 0..1 + self.below(16) {
            let at = if self.below(4) == 0 {
                self.below(bytes.len())
            } else {
                self.below(hot)
            };
            bytes[at] = match self.below(4) {
                0 => 0xFF,
                1 => 0x00,
                2 => bytes[at] ^ (1 << self.below(8)),
                _ => self.next() as u8,
            };
        }
    }
}
