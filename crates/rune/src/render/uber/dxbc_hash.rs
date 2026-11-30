// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "24693a539120b367eae034a7ad3a85c83ed42f81713aa8f4c11b6cbd07e32c7e";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "679431c3f5c159d461fecb095216c2ce7176cd39de5e8caf107b2531d5c869cc";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "c4d506fd4bb54e76f46689c7d62ebccf813f959f622b7976bdcebc417c0384c0";
