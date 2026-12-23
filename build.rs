fn main() {
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent".into()),
    )
    .expect("compile ui/app.slint");

    // Exe icon shown in Explorer / the taskbar (ui/unison-audio.ico, made by ui/make_icon.py).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/unison-audio.ico");
        embed_resource::compile("ui/unison-audio.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("embed exe icon");
    }
}
