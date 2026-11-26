// Incrusta el ícono (pato) y los datos de versión en Duckint.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/duckint.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/duckint.ico", "1")
            .set("ProductName", "Duckint")
            .set("FileDescription", "Duckint")
            .set("InternalName", "Duckint");
        res.compile().expect("no se pudo incrustar el ícono");
    }
}
