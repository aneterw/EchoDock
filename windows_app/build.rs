fn main() {
    println!("cargo:rerun-if-changed=../assets/EchoDock.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    let ico = std::path::Path::new(&manifest)
        .join("..")
        .join("assets")
        .join("EchoDock.ico");
    let rc_path = std::path::Path::new(&out).join("icon.rc");
    let escaped = ico.display().to_string().replace('\\', "\\\\");
    std::fs::write(&rc_path, format!("IDI_ICON1 ICON \"{escaped}\"\n")).unwrap();
    if let Err(e) = embed_resource::compile(&rc_path, embed_resource::NONE).manifest_required() {
        panic!("嵌入圖示失敗：{e}");
    }
}
