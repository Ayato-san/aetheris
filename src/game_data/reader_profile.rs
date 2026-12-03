//! Provenance and capabilities of the compiled local extractor.
use sha2::{Digest, Sha256};

/// This describes compiled production capabilities, not every native capability
/// of a neighboring research checkout. No runtime DLL download is involved.
pub fn current() -> serde_json::Value {
    serde_json::json!({
        "format":1,"engine":"unreal","implementation":"aetheris-rust",
        "decoder_revision":super::schema_set::reader_revision(),
        "cargo_lock_sha256":hex::encode(Sha256::digest(include_bytes!("../../Cargo.lock"))),
        "codecs":["none","oodle/oozextract@0.5.7","lz4/lz4_flex@0.11.6"],
        "external_native_libraries":[],"acl":false,"dotnet":false,"repak":false,
        "research_references":[
            {"project":"KiskEmu vendored CUE4Parse","revision":"8fa7095fe2566fd847fcdb81d745616135cd0a63","vendored_tree":"11aab6111219ea72a0bf831008cbaeb5b06a9b12","role":"format reference, not a distributed binary"},
            {"project":"CUE4Parse PR 492","revision":"581646ab615005d75c490d20f297fd4f394d60f6","role":"2.0.14 LZ4 offsets, stream headers and indexed ATBK format reference; client/schema compatibility remains explicit"},
            {"project":"CUE4Parse icon preparation","revision":"4d2301a8eb129f593f1c76ff82612400801f1a94","role":"offline maintainer tool only","patches":["Microsoft.Bcl.Memory=10.0.15","CentralPackageTransitivePinningEnabled=true"],"submodules_built":[]}
        ],
        "limits":"PAK v11 compact entries; IoStore v5; explicit supported DAT families; no ACL animation conversion or Unity TPK support"
    })
}
