// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "b794ea2b3e47e971934a8231e063c346ba884288c355c255b5bad238d857e3c4";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "482311211c519b54f4af1e2f2326fcee5b928d705008b5822815ae34a9c766ec";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "d61f94ab937d9078d594aada40b431973d0c8a5c1e23f489ae24d233092a0279";
