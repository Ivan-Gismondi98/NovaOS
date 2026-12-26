#![allow(unused)]

use chacha20::ChaCha20;
use chacha20::cipher::{KeyIvInit, StreamCipher};

/// NOVA OS: the output is unpredictable even to those who see part of it.
pub(crate) struct Rand(ChaCha20);

impl core::fmt::Debug for Rand {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Rand")
    }
}

impl Rand {
    pub(crate) fn new(seed: [u8; 32]) -> Self {
        Self(ChaCha20::new(&seed.into(), &[0; 12].into()))
    }

    pub(crate) fn rand_u32(&mut self) -> u32 {
        let mut bytes = [0; 4];
        // Fails only after 256 GiB of output.
        self.0.apply_keystream(&mut bytes);
        u32::from_le_bytes(bytes)
    }

    pub(crate) fn rand_u16(&mut self) -> u16 {
        self.rand_u32() as u16
    }

    pub(crate) fn rand_source_port(&mut self) -> u16 {
        loop {
            let res = self.rand_u16();
            if res > 1024 {
                return res;
            }
        }
    }
}
