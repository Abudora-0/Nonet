fn main() {
    println!("cargo:rerun-if-changed=res/nonet.rc");
    println!("cargo:rerun-if-changed=res/nonet.manifest");
    println!("cargo:rerun-if-changed=res/nonet.ico");
    embed_resource::compile("res/nonet.rc", embed_resource::NONE).manifest_required().unwrap();
}
