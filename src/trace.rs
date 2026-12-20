//! Registro de diagnóstico (trace.txt).

use std::io::Write;
use std::sync::atomic::AtomicU64;
pub static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
/// Peticiones revisadas por el bloqueador y cuántas bloqueó (para la foto de estado).
pub static CHECKED: AtomicU64 = AtomicU64::new(0);
pub static TICKS: AtomicU64 = AtomicU64::new(0);
pub static BLOCKED: AtomicU64 = AtomicU64::new(0);
/// Veces que se redibujó la barra y bytes que se le mandaron.
pub static RENDERS: AtomicU64 = AtomicU64::new(0);
pub static RENDER_BYTES: AtomicU64 = AtomicU64::new(0);
/// Se activa con la variable DUCKINT_TRACE (ruta del archivo) o creando `trace.on` en la
/// carpeta local (%LOCALAPPDATA%\Navegador): así queda activo también desde el acceso directo.
static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
const MAX_BYTES: u64 = 20 * 1024 * 1024;

fn open() -> Option<std::sync::Mutex<std::fs::File>> {
    let local = std::env::var_os("NAVEGADOR_HOME")
        .map(|h| std::path::PathBuf::from(h).join("local"))
        .or_else(|| dirs::data_local_dir().map(|d| d.join("Navegador")))?;
    let path = match std::env::var_os("DUCKINT_TRACE") {
        Some(p) => std::path::PathBuf::from(p),
        None if local.join("trace.on").exists() => local.join("trace.txt"),
        None => return None,
    };
    // Un archivo por uso diario: al pasar de 20 MB el anterior queda como trace-viejo.txt.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_file_name("trace-viejo.txt"));
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
    Some(std::sync::Mutex::new(f))
}

pub fn enabled() -> bool {
    FILE.get_or_init(open).is_some()
}

pub fn log(msg: &str) {
    let Some(m) = FILE.get_or_init(open) else { return };
    let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if let Ok(mut f) = m.lock() {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{t:9.3}s] {msg}",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
        );
    }
}

/// Solo el tipo de un mensaje JSON ("t"): nunca su contenido (puede traer contraseñas).
pub fn kind_of(body: &str) -> &str {
    body.split("\"t\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("?")
}
