// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "89d6cd6a201803adafcd276b08519f57971fd712ae28e2ccef6a37cce4986dcf";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "593f1781b30ec00e8b95a7583aa9c40fe8316ae81d25529c92896ca5b99cc016";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "851a730bc3f61af8a58f27c0636f28e926dd1fdb299f670c4f957d8169ccb614";
