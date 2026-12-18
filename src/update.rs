//! Actualización automática desde los releases de GitHub.
//!
//! Cada push a main compila Duckint en GitHub Actions y publica un release con la etiqueta
//! `build-<hora del commit en segundos Unix>` y el exe adjunto (`.github/workflows/release.yml`).
//! Al abrir, y luego cada 6 horas, Duckint mira el último release: si su commit es más nuevo que el
//! propio, baja el exe y lo cambia por el instalado (un exe abierto no se puede sobrescribir, pero sí
//! renombrar). La versión nueva corre desde el próximo inicio: basta con reiniciar.
//!
//! Solo actúa sobre la copia instalada en `%LOCALAPPDATA%\Programs\Duckint`: un exe en
//! `target\release` es de desarrollo y no se toca. Una compilación local se compara por la hora de
//! su commit, así que nunca se reemplaza por un release más viejo que el código con que se compiló.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const REPO: &str = "patfloresa/Duckint";
const ASSET: &str = "Duckint.exe";
const EVERY: Duration = Duration::from_secs(6 * 3600);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Hora (Unix) del commit con que se compiló este exe; 0 si se compiló fuera de git.
pub fn built_at() -> u64 {
    env!("DUCKINT_COMMIT_TIME").parse().unwrap_or(0)
}

/// Lanza la revisión en otro hilo. `done` recibe el texto del aviso cuando quedó instalada una versión nueva.
pub fn start(done: impl Fn(String) + Send + 'static) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent().map(Path::to_path_buf) else { return };
    remove_old(&dir);
    if !is_installed(&dir) {
        return;
    }
    std::thread::spawn(move || {
        let mut current = built_at();
        loop {
            match check(&exe, current) {
                Ok(Some((at, label))) => {
                    current = at;
                    crate::trace::log(&format!("actualización instalada: {label}"));
                    done(format!("Duckint se actualizó ({label}). Reinícialo para usar la versión nueva."));
                }
                Ok(None) => {}
                Err(e) => crate::trace::log(&format!("actualización: {e}")),
            }
            std::thread::sleep(EVERY);
        }
    });
}

fn is_installed(dir: &Path) -> bool {
    let Some(local) = dirs::data_local_dir() else { return false };
    let want = local.join(r"Programs\Duckint");
    dir.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(want.to_string_lossy().trim_end_matches('\\'))
}

/// Borra los exe viejos que dejó una actualización (o el instalador). Si alguno sigue abierto, queda para la próxima.
fn remove_old(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("Duckint.exe.old") || name == "Duckint.exe.new" {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let curl = Path::new(&std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join(r"System32\curl.exe");
    let out = Command::new(curl)
        .args(["-fsSL", "--max-time", "300", "-H", "User-Agent: Duckint"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("no se pudo ejecutar curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl falló: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout)
}

/// Etiqueta `build-<segundos>` → segundos.
fn tag_time(tag: &str) -> Option<u64> {
    tag.strip_prefix("build-")?.parse().ok()
}

/// Mira el último release y, si es más nuevo, lo instala. Devuelve su hora de commit y un nombre para mostrar.
fn check(exe: &Path, current: u64) -> Result<Option<(u64, String)>, String> {
    let api = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = curl(&["-H", "Accept: application/vnd.github+json", &api])?;
    let rel: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("respuesta inválida: {e}"))?;
    let Some(at) = rel["tag_name"].as_str().and_then(tag_time) else { return Ok(None) };
    if at <= current {
        return Ok(None);
    }
    let asset = rel["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == ASSET))
        .ok_or("el release no trae Duckint.exe")?;
    let url = asset["browser_download_url"].as_str().ok_or("el release no trae la URL del exe")?;
    let size = asset["size"].as_u64().unwrap_or(0);

    let new = exe.with_file_name("Duckint.exe.new");
    let new_s = new.to_string_lossy().to_string();
    curl(&["-o", &new_s, url])?;
    if let Err(e) = verify(&new, size) {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    swap(exe, &new)?;
    let label = rel["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(rel["tag_name"].as_str().unwrap_or("")).to_string();
    Ok(Some((at, label)))
}

/// La descarga tiene el tamaño anunciado y es un ejecutable de Windows.
fn verify(file: &Path, size: u64) -> Result<(), String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if size == 0 || bytes.len() as u64 != size {
        return Err(format!("descarga incompleta ({} de {size} bytes)", bytes.len()));
    }
    if !bytes.starts_with(b"MZ") {
        return Err("la descarga no es un ejecutable".into());
    }
    Ok(())
}

/// Cambia el exe instalado por el nuevo. Si algo falla, deja el de antes en su lugar.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let old: PathBuf = exe.with_file_name(format!("Duckint.exe.old-{secs}"));
    std::fs::rename(exe, &old).map_err(|e| format!("no se pudo apartar el exe actual: {e}"))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("no se pudo poner el exe nuevo: {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etiquetas() {
        assert_eq!(tag_time("build-1765000000"), Some(1765000000));
        assert_eq!(tag_time("v0.1.0"), None);
        assert_eq!(tag_time("build-x"), None);
    }

    #[test]
    fn cambia_el_exe_y_verifica() {
        let d = std::env::temp_dir().join(format!("duckint-update-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("Duckint.exe");
        let new = d.join("Duckint.exe.new");
        std::fs::write(&exe, b"MZviejo").unwrap();
        std::fs::write(&new, b"MZnuevo!").unwrap();
        assert!(verify(&new, 3).is_err());
        verify(&new, 8).unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZnuevo!");
        remove_old(&d);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
