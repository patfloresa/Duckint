// Incrusta el ícono (pato) y los datos de versión en Duckint.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/duckint.ico");
    // Huella del ícono: al arrancar, Duckint la compara con la de la vez anterior y, si cambió,
    // le pide a Windows refrescar los íconos en caché (menú Inicio, escritorio, barra de tareas).
    let ico = std::fs::read("assets/duckint.ico").expect("falta assets/duckint.ico");
    let hash = ico.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    println!("cargo:rustc-env=DUCKINT_ICON_HASH={hash:016x}");

    // Commit con que se compila: la actualización automática compara su hora con la del último release.
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/logs/HEAD");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let time = git(&["log", "-1", "--format=%ct"]).unwrap_or_else(|| "0".into());
    let sha = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "local".into());
    println!("cargo:rustc-env=DUCKINT_COMMIT_TIME={time}");
    println!("cargo:rustc-env=DUCKINT_COMMIT={sha}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/duckint.ico", "1")
            .set("ProductName", "Duckint")
            .set("FileDescription", "Duckint")
            .set("InternalName", "Duckint");
        res.compile().expect("no se pudo incrustar el ícono");
    }
}
