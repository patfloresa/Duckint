//! Importación desde otros navegadores basados en Chromium (ver `SOURCES`).
//!
//! - Marcadores: `Bookmarks` (JSON).
//! - Pestañas: último `Sessions/Session_*` (formato SNSS de Chromium). Con el navegador abierto, el archivo
//!   de la sesión en curso está bloqueado y se usa el más reciente que se pueda leer.
//! - Historial: `History` (SQLite), copiado a un temporal porque el navegador lo tiene abierto.
//! - Contraseñas: `Login Data` (SQLite). Las cifradas con "v10" se descifran con la llave de
//!   `Local State` (DPAPI del usuario). Las "v20" (cifrado ligado a la app, Chromium 127+) solo las
//!   puede descifrar el propio navegador: para esas se usa el CSV que exporta, que se borra al terminar.

use crate::store::{Bookmark, SessionTab};
use aes_gcm::aead::{Aead, KeyInit, Nonce};
use aes_gcm::Aes256Gcm;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Navegador de origen soportado. Para agregar otro basado en Chromium basta una fila en `SOURCES`.
pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    /// Carpeta de datos, dentro de %LOCALAPPDATA% (o de %APPDATA% si `roaming`).
    dir: &'static str,
    roaming: bool,
    /// Página donde se exportan las contraseñas a CSV.
    pub passwords_page: &'static str,
}

pub const SOURCES: &[Source] = &[
    Source { id: "brave", name: "Brave", dir: r"BraveSoftware\Brave-Browser\User Data", roaming: false, passwords_page: "brave://password-manager/settings" },
    Source { id: "edge", name: "Edge", dir: r"Microsoft\Edge\User Data", roaming: false, passwords_page: "edge://wallet/passwords" },
    Source { id: "chrome", name: "Chrome", dir: r"Google\Chrome\User Data", roaming: false, passwords_page: "chrome://password-manager/settings" },
    Source { id: "vivaldi", name: "Vivaldi", dir: r"Vivaldi\User Data", roaming: false, passwords_page: "vivaldi://password-manager/settings" },
    Source { id: "opera", name: "Opera", dir: r"Opera Software\Opera Stable", roaming: true, passwords_page: "opera://password-manager/settings" },
];

/// Los navegadores de `SOURCES` con un perfil en este usuario (se revisa una vez por ejecución).
pub fn installed() -> &'static [&'static Source] {
    static FOUND: std::sync::OnceLock<Vec<&'static Source>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| SOURCES.iter().filter(|s| Browser::open(s).is_ok()).collect())
}

pub struct Browser {
    pub source: &'static Source,
    user_data: PathBuf,
    profile: PathBuf,
}

pub struct Login {
    pub origin: String,
    pub username: String,
    pub password: Zeroizing<String>,
}

pub struct Passwords {
    pub logins: Vec<Login>,
    /// Filas que no se pudieron descifrar fuera del navegador (v20).
    pub locked: usize,
}

pub struct Tabs {
    pub tabs: Vec<SessionTab>,
    /// true si se usó una sesión anterior porque la actual está bloqueada (navegador abierto).
    pub stale: bool,
}

pub struct HistoryItem {
    pub url: String,
    pub title: String,
    pub ts: u64,
    pub count: u32,
}

impl Browser {
    /// Navegador por id (`SOURCES`).
    pub fn locate(id: &str) -> Result<Self, String> {
        Self::open(SOURCES.iter().find(|s| s.id == id).ok_or("Navegador de origen desconocido")?)
    }

    /// Último perfil usado según `Local State`, o "Default".
    fn open(source: &'static Source) -> Result<Self, String> {
        let base = if source.roaming { dirs::config_dir() } else { dirs::data_local_dir() };
        let user_data = base.ok_or("No se encontró la carpeta de datos")?.join(source.dir);
        let last = read_json(&user_data.join("Local State"))
            .ok()
            .and_then(|v| v["profile"]["last_used"].as_str().map(str::to_string))
            .filter(|p| user_data.join(p).is_dir())
            .unwrap_or_else(|| "Default".into());
        let profile = user_data.join(last);
        if !profile.is_dir() {
            return Err(format!("No se encontró {} en este usuario de Windows", source.name));
        }
        Ok(Self { source, user_data, profile })
    }

    // ---------- marcadores ----------

    pub fn bookmarks(&self) -> Result<Vec<Bookmark>, String> {
        let v = read_json(&self.profile.join("Bookmarks")).map_err(|e| format!("Marcadores de {}: {e}", self.source.name))?;
        let mut out = Vec::new();
        for root in ["bookmark_bar", "other", "synced"] {
            walk_bookmarks(&v["roots"][root], &mut out);
        }
        Ok(out)
    }

    // ---------- pestañas ----------

    pub fn tabs(&self) -> Result<Tabs, String> {
        let dir = self.profile.join("Sessions");
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)
            .map_err(|_| format!("{} no tiene sesiones guardadas", self.source.name))?
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("Session_"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        let mut stale = false;
        for (_, path) in files {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let tabs = parse_snss(&bytes);
                    if !tabs.is_empty() {
                        return Ok(Tabs { tabs, stale });
                    }
                }
                Err(_) => stale = true, // bloqueado por el navegador: la sesión en curso
            }
        }
        Err(if stale {
            format!("Cierra {} para importar sus pestañas (el archivo de la sesión está en uso)", self.source.name)
        } else {
            format!("No se encontraron pestañas en las sesiones de {}", self.source.name)
        })
    }

    // ---------- historial ----------

    pub fn history(&self, limit: usize) -> Result<Vec<HistoryItem>, String> {
        let tmp = TempCopy::new(&self.profile.join("History"))?;
        let db = open_ro(&tmp.0)?;
        let mut st = db
            .prepare(
                "SELECT url, title, visit_count, last_visit_time FROM urls \
                 WHERE hidden = 0 AND (url LIKE 'http%' OR url LIKE 'file:%') \
                 ORDER BY last_visit_time DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([limit as i64], |r| {
                Ok(HistoryItem {
                    url: r.get(0)?,
                    title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    count: r.get::<_, i64>(2)?.clamp(1, u32::MAX as i64) as u32,
                    ts: webkit_to_unix(r.get(3)?),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    // ---------- íconos ----------

    /// Favicons PNG del navegador (base `Favicons`) para los hosts pedidos: host → PNG (el más grande ≤ 32 px).
    pub fn favicons(&self, hosts: &std::collections::HashSet<String>) -> Result<HashMap<String, Vec<u8>>, String> {
        let tmp = TempCopy::new(&self.profile.join("Favicons"))?;
        let db = open_ro(&tmp.0)?;
        let mut st = db
            .prepare(
                "SELECT m.page_url, b.image_data FROM icon_mapping m \
                 JOIN favicon_bitmaps b ON b.icon_id = m.icon_id \
                 WHERE b.width <= 32 AND length(b.image_data) > 0 ORDER BY b.width DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))
            .map_err(|e| e.to_string())?;
        let mut out = HashMap::new();
        for (page, png) in rows.filter_map(Result::ok) {
            if let Some(h) = crate::favicons::key(&page) {
                if hosts.contains(&h) && !out.contains_key(&h) {
                    out.insert(h, png);
                }
            }
        }
        Ok(out)
    }

    // ---------- contraseñas ----------

    pub fn passwords(&self) -> Result<Passwords, String> {
        let key = self.os_crypt_key();
        let tmp = TempCopy::new(&self.profile.join("Login Data"))?;
        let db = open_ro(&tmp.0)?;
        let mut st = db
            .prepare("SELECT origin_url, username_value, password_value FROM logins WHERE blacklisted_by_user = 0")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?)))
            .map_err(|e| e.to_string())?;
        let mut out = Passwords { logins: Vec::new(), locked: 0 };
        for (url, user, blob) in rows.filter_map(Result::ok) {
            let Some(origin) = web_origin(&url) else { continue };
            let blob = Zeroizing::new(blob);
            if blob.is_empty() {
                continue;
            }
            let plain = match (&key, blob.get(..3)) {
                (Some(k), Some(b"v10" | b"v11")) => decrypt_gcm(k, &blob[3..]),
                _ => None,
            };
            match plain {
                Some(p) => out.logins.push(Login { origin, username: user, password: p }),
                None => out.locked += 1,
            }
        }
        Ok(out)
    }

    /// Llave AES de `Local State` → os_crypt.encrypted_key ("DPAPI" + blob protegido por DPAPI).
    fn os_crypt_key(&self) -> Option<Zeroizing<Vec<u8>>> {
        let v = read_json(&self.user_data.join("Local State")).ok()?;
        let raw = B64.decode(v["os_crypt"]["encrypted_key"].as_str()?).ok()?;
        let blob = raw.strip_prefix(b"DPAPI")?;
        crate::vault::dpapi_unprotect(blob, None).ok().map(Zeroizing::new)
    }
}

/// Busca en Descargas el CSV de contraseñas más reciente exportado por un navegador Chromium
/// (cabecera `name,url,username,password`).
pub fn find_password_csv(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("csv")) {
            continue;
        }
        let Ok(head) = std::fs::read(&p).map(|b| b.into_iter().take(200).collect::<Vec<u8>>()) else { continue };
        let head = String::from_utf8_lossy(&head).trim_start_matches('\u{feff}').to_ascii_lowercase();
        if !head.starts_with("name,url,username,password") {
            continue;
        }
        let Ok(m) = e.metadata().and_then(|m| m.modified()) else { continue };
        if best.as_ref().is_none_or(|b| m > b.0) {
            best = Some((m, p));
        }
    }
    best.map(|b| b.1)
}

/// Lee el CSV exportado (name,url,username,password[,note]).
pub fn read_password_csv(path: &Path) -> Result<Vec<Login>, String> {
    let bytes = Zeroizing::new(std::fs::read(path).map_err(|e| format!("No se pudo leer el CSV: {e}"))?);
    let text = Zeroizing::new(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string());
    let rows = parse_csv(&text);
    let header: Vec<String> = rows.first().ok_or("CSV vacío")?.iter().map(|s| s.to_ascii_lowercase()).collect();
    let col = |n: &str| header.iter().position(|h| h == n);
    let (Some(cu), Some(cn), Some(cp)) = (col("url"), col("username"), col("password")) else {
        return Err("El CSV no tiene las columnas url, username y password".into());
    };
    Ok(rows
        .iter()
        .skip(1)
        .filter_map(|r| {
            let origin = web_origin(r.get(cu)?)?;
            let pass = r.get(cp)?;
            if pass.is_empty() {
                return None;
            }
            Some(Login { origin, username: r.get(cn).cloned().unwrap_or_default(), password: Zeroizing::new(pass.clone()) })
        })
        .collect())
}

/// Sobrescribe el archivo con ceros y lo borra.
pub fn shred(path: &Path) -> Result<(), String> {
    if let Ok(m) = std::fs::metadata(path) {
        let _ = std::fs::write(path, vec![0u8; m.len() as usize]);
    }
    std::fs::remove_file(path).map_err(|e| format!("No se pudo borrar {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------

fn read_json(path: &Path) -> Result<Value, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&b).map_err(|e| e.to_string())
}

fn walk_bookmarks(node: &Value, out: &mut Vec<Bookmark>) {
    match node["type"].as_str() {
        Some("url") => {
            if let Some(url) = node["url"].as_str().filter(|u| u.starts_with("http") || u.starts_with("file:")) {
                let title = node["name"].as_str().unwrap_or("").to_string();
                out.push(Bookmark { title: if title.is_empty() { url.to_string() } else { title }, url: url.to_string(), folder: String::new() });
            }
        }
        _ => {
            for c in node["children"].as_array().into_iter().flatten() {
                walk_bookmarks(c, out);
            }
        }
    }
}

/// Origen como lo guarda la bóveda (https://sitio[:puerto]); descarta android:// y similares.
fn web_origin(u: &str) -> Option<String> {
    let url = url::Url::parse(u).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

fn decrypt_gcm(key: &[u8], data: &[u8]) -> Option<Zeroizing<String>> {
    if data.len() < 12 + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let nonce = Nonce::<Aes256Gcm>::try_from(&data[..12]).ok()?;
    let plain = Zeroizing::new(cipher.decrypt(&nonce, &data[12..]).ok()?);
    String::from_utf8(plain.to_vec()).ok().map(Zeroizing::new)
}

/// Microsegundos desde 1601-01-01 → segundos Unix.
fn webkit_to_unix(t: i64) -> u64 {
    (t / 1_000_000 - 11_644_473_600).max(0) as u64
}

fn open_ro(path: &Path) -> Result<rusqlite::Connection, String> {
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("No se pudo abrir la base del navegador: {e}"))
}

/// Copia temporal de una base SQLite (y su -wal) que se borra al soltarla.
struct TempCopy(PathBuf);

impl TempCopy {
    fn new(src: &Path) -> Result<Self, String> {
        let name = src.file_name().map(|n| n.to_string_lossy().replace(' ', "_")).unwrap_or_default();
        let dst = std::env::temp_dir().join(format!("navegador-import-{}-{name}", std::process::id()));
        std::fs::copy(src, &dst).map_err(|e| format!("No se pudo leer {}: {e}", src.display()))?;
        let wal = PathBuf::from(format!("{}-wal", src.display()));
        if wal.exists() {
            let _ = std::fs::copy(&wal, format!("{}-wal", dst.display()));
        }
        Ok(Self(dst))
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let p = PathBuf::from(format!("{}{suffix}", self.0.display()));
            if p.exists() {
                let _ = shred(&p);
            }
        }
    }
}

// ---------- SNSS (sesiones de Chromium) ----------

const CMD_SET_TAB_WINDOW: u8 = 0;
const CMD_SET_TAB_INDEX: u8 = 2;
const CMD_PRUNED_FROM_BACK: u8 = 5;
const CMD_UPDATE_NAVIGATION: u8 = 6;
const CMD_SELECTED_NAV_INDEX: u8 = 7;
const CMD_SET_WINDOW_TYPE: u8 = 9;
const CMD_PRUNED_FROM_FRONT: u8 = 11;
const CMD_PINNED: u8 = 12;
const CMD_TAB_CLOSED: u8 = 16;
const CMD_WINDOW_CLOSED: u8 = 17;
const CMD_PRUNED: u8 = 24;

#[derive(Default)]
struct SnssTab {
    window: i32,
    index: i32,
    selected: i32,
    pinned: bool,
    closed: bool,
    navs: HashMap<i32, (String, String)>,
    order: u32,
}

fn i32_at(b: &[u8], off: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// Lee un "Pickle" de UpdateTabNavigation: tab_id, índice, url (UTF-8), título (UTF-16).
fn parse_navigation(p: &[u8]) -> Option<(i32, i32, String, String)> {
    let mut off = 4; // cabecera del pickle: tamaño del contenido
    let tab = i32_at(p, off)?;
    let idx = i32_at(p, off + 4)?;
    off += 8;
    let len = i32_at(p, off)? as usize;
    off += 4;
    let url = String::from_utf8_lossy(p.get(off..off + len)?).into_owned();
    off += (len + 3) & !3;
    let tlen = i32_at(p, off).unwrap_or(0).max(0) as usize;
    off += 4;
    let title = p
        .get(off..off + tlen * 2)
        .map(|t| String::from_utf16_lossy(&t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
        .unwrap_or_default();
    Some((tab, idx, url, title))
}

fn entry(tabs: &mut HashMap<i32, SnssTab>, t: i32, order: u32) -> &mut SnssTab {
    tabs.entry(t).or_insert_with(|| SnssTab { order, ..Default::default() })
}

fn parse_snss(b: &[u8]) -> Vec<SessionTab> {
    if b.len() < 8 || &b[..4] != b"SNSS" {
        return Vec::new();
    }
    let mut tabs: HashMap<i32, SnssTab> = HashMap::new();
    let mut closed_windows: Vec<i32> = Vec::new();
    let mut window_type: HashMap<i32, i32> = HashMap::new();
    let mut seq = 0u32;
    let mut off = 8;
    while off + 2 <= b.len() {
        let size = u16::from_le_bytes([b[off], b[off + 1]]) as usize;
        off += 2;
        if size == 0 || off + size > b.len() {
            break;
        }
        let id = b[off];
        let p = &b[off + 1..off + size];
        off += size;
        seq += 1;
        let s = seq;
        match id {
            CMD_SET_TAB_WINDOW => {
                if let (Some(w), Some(t)) = (i32_at(p, 0), i32_at(p, 4)) {
                    entry(&mut tabs, t, s).window = w;
                }
            }
            CMD_SET_TAB_INDEX => {
                if let (Some(t), Some(i)) = (i32_at(p, 0), i32_at(p, 4)) {
                    entry(&mut tabs, t, s).index = i;
                }
            }
            CMD_SELECTED_NAV_INDEX => {
                if let (Some(t), Some(i)) = (i32_at(p, 0), i32_at(p, 4)) {
                    entry(&mut tabs, t, s).selected = i;
                }
            }
            CMD_UPDATE_NAVIGATION => {
                if let Some((t, i, url, title)) = parse_navigation(p) {
                    entry(&mut tabs, t, s).navs.insert(i, (url, title));
                }
            }
            CMD_PINNED => {
                if let Some(t) = i32_at(p, 0) {
                    entry(&mut tabs, t, s).pinned = p.get(4).is_some_and(|&x| x != 0);
                }
            }
            CMD_TAB_CLOSED => {
                if let Some(t) = i32_at(p, 0) {
                    entry(&mut tabs, t, s).closed = true;
                }
            }
            CMD_WINDOW_CLOSED => {
                if let Some(w) = i32_at(p, 0) {
                    closed_windows.push(w);
                }
            }
            CMD_SET_WINDOW_TYPE => {
                if let (Some(w), Some(ty)) = (i32_at(p, 0), i32_at(p, 4)) {
                    window_type.insert(w, ty);
                }
            }
            CMD_PRUNED_FROM_BACK => {
                if let (Some(t), Some(i)) = (i32_at(p, 0), i32_at(p, 4)) {
                    entry(&mut tabs, t, s).navs.retain(|k, _| *k < i);
                }
            }
            CMD_PRUNED_FROM_FRONT => {
                if let (Some(t), Some(n)) = (i32_at(p, 0), i32_at(p, 4)) {
                    let tb = entry(&mut tabs, t, s);
                    tb.navs = tb.navs.drain().filter(|(k, _)| *k >= n).map(|(k, v)| (k - n, v)).collect();
                    tb.selected = (tb.selected - n).max(0);
                }
            }
            CMD_PRUNED => {
                if let (Some(t), Some(i), Some(n)) = (i32_at(p, 0), i32_at(p, 4), i32_at(p, 8)) {
                    let tb = entry(&mut tabs, t, s);
                    tb.navs = tb
                        .navs
                        .drain()
                        .filter(|(k, _)| *k < i || *k >= i + n)
                        .map(|(k, v)| (if k >= i + n { k - n } else { k }, v))
                        .collect();
                }
            }
            _ => {}
        }
    }
    let mut list: Vec<SnssTab> = tabs
        .into_values()
        .filter(|t| !t.closed && !closed_windows.contains(&t.window))
        .filter(|t| window_type.get(&t.window).is_none_or(|&ty| ty == 0)) // solo ventanas normales
        .collect();
    // Ventanas en el orden en que aparecen; dentro de cada una, por índice de pestaña.
    let mut first: HashMap<i32, u32> = HashMap::new();
    for t in &list {
        let e = first.entry(t.window).or_insert(t.order);
        *e = (*e).min(t.order);
    }
    list.sort_by_key(|t| (first[&t.window], t.index));
    list.into_iter()
        .filter_map(|t| {
            let (url, title) = t
                .navs
                .get(&t.selected)
                .or_else(|| t.navs.iter().filter(|(k, _)| **k <= t.selected).max_by_key(|(k, _)| **k).map(|(_, v)| v))
                .or_else(|| t.navs.iter().max_by_key(|(k, _)| **k).map(|(_, v)| v))?
                .clone();
            (url.starts_with("http") || url.starts_with("file:")).then_some(SessionTab { url, title, pinned: t.pinned })
        })
        .collect()
}

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_con_comillas() {
        let r = parse_csv("name,url,username,password\n\"a,b\",https://x.cl/login,ana,\"p\"\"w\"\n");
        assert_eq!(r[1], vec!["a,b", "https://x.cl/login", "ana", "p\"w"]);
    }

    #[test]
    fn snss_minimo() {
        let mut f = b"SNSS\x03\0\0\0".to_vec();
        let mut cmd = |id: u8, p: &[u8]| {
            f.extend_from_slice(&((p.len() + 1) as u16).to_le_bytes());
            f.push(id);
            f.extend_from_slice(p);
        };
        let ints = |v: &[i32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        cmd(CMD_SET_TAB_WINDOW, &ints(&[1, 7]));
        cmd(CMD_SET_TAB_INDEX, &ints(&[7, 0]));
        let url = b"https://ejemplo.cl/"; // 19 bytes → relleno a 20
        let mut nav = ints(&[0, 7, 0, url.len() as i32]);
        nav.extend_from_slice(url);
        nav.push(0);
        nav.extend_from_slice(&ints(&[2]));
        nav.extend_from_slice(&[b'H', 0, b'i', 0]);
        cmd(CMD_UPDATE_NAVIGATION, &nav);
        cmd(CMD_SELECTED_NAV_INDEX, &ints(&[7, 0]));
        let t = parse_snss(&f);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].url, "https://ejemplo.cl/");
        assert_eq!(t[0].title, "Hi");
    }
}

#[cfg(test)]
mod real {
    /// Lectura real de los navegadores instalados (solo conteos). `cargo test real_browsers -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_browsers() {
        for s in super::installed() {
        let b = super::Browser::open(s).unwrap();
        println!("== {}", s.name);
        println!("marcadores: {:?}", b.bookmarks().map(|v| v.len()));
        match b.tabs() {
            Ok(t) => println!("pestañas: {} (stale={}) hosts: {:?}", t.tabs.len(), t.stale,
                t.tabs.iter().take(8).map(|t| url::Url::parse(&t.url).ok().and_then(|u| u.host_str().map(str::to_string))).collect::<Vec<_>>()),
            Err(e) => println!("pestañas: ERR {e}"),
        }
        println!("historial: {:?}", b.history(5000).map(|v| v.len()));
        match b.passwords() {
            Ok(p) => println!("contraseñas: descifradas={} bloqueadas={}", p.logins.len(), p.locked),
            Err(e) => println!("contraseñas: ERR {e}"),
        }
        }
    }
}

#[cfg(test)]
mod real_origins {
    /// Solo orígenes (sin usuarios ni contraseñas). `cargo test real_origins -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_origins() {
        let b = super::Browser::locate("brave").unwrap();
        let tmp = super::TempCopy::new(&b.profile.join("Login Data")).unwrap();
        let db = super::open_ro(&tmp.0).unwrap();
        let mut st = db.prepare("SELECT origin_url, signon_realm, blacklisted_by_user, length(password_value) FROM logins").unwrap();
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))).unwrap();
        for r in rows.flatten() {
            let host = url::Url::parse(&r.0).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or(r.0.clone());
            println!("ORIGIN {host} realm={} bl={} pwlen={}", r.1, r.2, r.3);
        }
    }
}
