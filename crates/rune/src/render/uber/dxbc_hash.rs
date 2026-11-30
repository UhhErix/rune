// Written by `cargo run -p rune --example regen_dxbc` on Windows, the one way to regenerate the uber bytecode:
// it also writes the pinned fragments and their hashes (dxbc_pinned_hash.rs), which nothing else updates.
pub(super) const UBER_DXBC_WGSL_BLAKE3: &str = "54cf4ecac7c63a8167b7c6b1f4bc76d45e255ddebc820dedcdbaa424a0b3b801";
pub(super) const UBER_DXBC_ABI_FNV64: u64 = 0x6b9932e7795ec011;
#[cfg(test)]
pub(super) const UBER_DXBC_HLSL_BLAKE3: &str = "436d9320b1b9e03c1de9710e879c96e62f41b3985a9e7d5daf761627a1384012";
#[cfg(test)]
pub(super) const UBER_DXBC_DUAL_HLSL_BLAKE3: &str = "7b082aad643fb3091c51a8fc75770b1fdf18f1ff3d8b6c6cf93978b7dad67593";
