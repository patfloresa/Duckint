//! Una sola instancia: si Duckint ya está abierto, la segunda ejecución (por ejemplo al abrir un
//! enlace desde otra aplicación con Duckint como navegador predeterminado) le entrega las URLs y se cierra.
//!
//! La instancia principal escucha en 127.0.0.1 en un puerto libre y anota el puerto y un token
//! aleatorio en `instance.txt` dentro de su carpeta local. Sin el token no acepta nada.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn file(local: &Path) -> PathBuf {
    local.join("instance.txt")
}

/// Intenta entregar las URLs a una instancia abierta. Devuelve true si la otra instancia las recibió.
pub fn forward(local: &Path, urls: &[String]) -> bool {
    let Ok(text) = std::fs::read_to_string(file(local)) else { return false };
    let mut parts = text.split_whitespace();
    let (Some(port), Some(token)) = (parts.next().and_then(|p| p.parse::<u16>().ok()), parts.next()) else {
        return false;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut msg = format!("{token}\n");
    for u in urls {
        msg.push_str(u);
        msg.push('\n');
    }
    if s.write_all(msg.as_bytes()).is_err() || s.shutdown(std::net::Shutdown::Write).is_err() {
        return false;
    }
    let mut reply = String::new();
    s.read_to_string(&mut reply).is_ok() && reply == "ok"
}

/// Queda escuchando en segundo plano; cada mensaje válido llama a `on_urls` (lista vacía = solo traer al frente).
pub fn listen(local: &Path, on_urls: impl Fn(Vec<String>) + Send + 'static) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let token: String = {
        use aes_gcm::aead::Generate;
        <[u8; 16]>::generate().iter().map(|b| format!("{b:02x}")).collect()
    };
    let _ = std::fs::create_dir_all(local);
    if std::fs::write(file(local), format!("{port} {token}")).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(s) = conn else { continue };
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = Vec::new();
            if (&s).take(64 * 1024).read_to_end(&mut buf).is_err() {
                continue;
            }
            let Ok(text) = String::from_utf8(buf) else { continue };
            let mut lines = text.lines();
            if lines.next() != Some(token.as_str()) {
                continue;
            }
            let urls: Vec<String> = lines.map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
            let _ = (&s).write_all(b"ok");
            on_urls(urls);
        }
    });
}

/// Borra el archivo de la instancia al salir.
pub fn release(local: &Path) {
    let _ = std::fs::remove_file(file(local));
}
