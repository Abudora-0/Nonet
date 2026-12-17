fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", cfg).unwrap();
    println!("cargo:rerun-if-changed=res/settings.rc");
    println!("cargo:rerun-if-changed=res/nonet.ico");
    embed_resource::compile("res/settings.rc", embed_resource::NONE).manifest_required().unwrap();
}
