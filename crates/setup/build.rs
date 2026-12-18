use std::path::PathBuf;

// Packs the release binaries into one compressed blob that the installer carries inside itself.
// Build the agent and settings in release mode first. Without them the payload is empty.
fn main() {
    // NONET_PAYLOAD_DIR points at another release folder, for builds made with a different target dir.
    println!("cargo:rerun-if-env-changed=NONET_PAYLOAD_DIR");
    let root = std::env::var_os("NONET_PAYLOAD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../target/release"));
    let files = ["nonet.exe", "nonet-settings.exe"];
    let mut blob: Vec<u8> = Vec::new();
    let mut count = 0u32;
    let mut body: Vec<u8> = Vec::new();
    for name in files {
        let path = root.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        let Ok(raw) = std::fs::read(&path) else { continue };
        let packed = miniz_oxide::deflate::compress_to_vec(&raw, 9);
        body.push(name.len() as u8);
        body.extend(name.as_bytes());
        body.extend((raw.len() as u32).to_le_bytes());
        body.extend((packed.len() as u32).to_le_bytes());
        body.extend(packed);
        count += 1;
    }
    blob.extend(count.to_le_bytes());
    blob.extend(body);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.bin");
    std::fs::write(out, blob).unwrap();

    println!("cargo:rerun-if-changed=res/setup.rc");
    println!("cargo:rerun-if-changed=res/setup.manifest");
    embed_resource::compile("res/setup.rc", embed_resource::NONE).manifest_required().unwrap();
}
