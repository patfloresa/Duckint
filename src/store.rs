//! Marcadores y sesión (pestañas abiertas), guardados como JSON en %APPDATA%\Navegador.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    /// Carpeta (nombre); vacío = suelto en la barra. Los marcadores viejos no lo traen.
    #[serde(default)]
    pub folder: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}

/// Pestañas de una ventana y su posición/tamaño en pantalla (unidades físicas).
#[derive(Serialize, Deserialize, Default)]
pub struct SessionWin {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
    #[serde(default)]
    pub bounds: Option<(i32, i32, u32, u32)>,
    #[serde(default)]
    pub maximized: bool,
}

/// La primera ventana va en `tabs`/`active` (formato de siempre); las demás, en `windows`.
#[derive(Serialize, Deserialize, Default)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
    #[serde(default)]
    pub bounds: Option<(i32, i32, u32, u32)>,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<SessionWin>,
}

pub const ENGINES: &[(&str, &str, &str)] = &[
    ("google", "Google", "https://www.google.com/search?q=%s"),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("bing", "Bing", "https://www.bing.com/search?q=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s"),
];

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// google | duckduckgo | bing | brave | custom
    pub search: String,
    /// Plantilla con %s, usada si search = custom.
    pub custom_search: String,
    /// system | light | dark
    pub theme: String,
    /// blue | green | purple | orange | pink
    pub accent: String,
    /// Minutos sin usar antes de suspender una pestaña (0 = nunca).
    pub suspend_minutes: u64,
    /// Minutos sin uso antes de bloquear la bóveda.
    pub autolock_minutes: u64,
    /// Bloqueo de anuncios y rastreadores (motor adblock de Brave con EasyList + EasyPrivacy).
    pub adblock: bool,
    /// Anti-rastreo: prevención de rastreo estricta de WebView2, Global Privacy Control y
    /// quitar utm_*/fbclid/gclid… de las URLs.
    pub antitrack: bool,
    /// Aceleración por hardware de WebView2. Se aplica al reiniciar Duckint.
    pub gpu: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            search: "google".into(),
            custom_search: String::new(),
            theme: "system".into(),
            accent: "blue".into(),
            suspend_minutes: 10,
            autolock_minutes: 15,
            adblock: true,
            antitrack: true,
            gpu: true,
        }
    }
}

impl Settings {
    pub fn search_template(&self) -> &str {
        if self.search == "custom" && self.custom_search.contains("%s") {
            return &self.custom_search;
        }
        ENGINES.iter().find(|e| e.0 == self.search).map(|e| e.2).unwrap_or(ENGINES[0].2)
    }

    pub fn search_name(&self) -> &str {
        if self.search == "custom" && self.custom_search.contains("%s") {
            return "buscador personalizado";
        }
        ENGINES.iter().find(|e| e.0 == self.search).map(|e| e.1).unwrap_or(ENGINES[0].1)
    }

    /// Valida lo que llega desde la interfaz.
    pub fn sanitized(mut self) -> Result<Self, String> {
        if self.search == "custom" {
            let c = self.custom_search.trim().to_string();
            if !(c.starts_with("https://") || c.starts_with("http://")) || !c.contains("%s") {
                return Err("El buscador personalizado debe empezar con https:// y contener %s".into());
            }
            self.custom_search = c;
        } else if !ENGINES.iter().any(|e| e.0 == self.search) {
            self.search = "google".into();
        }
        if !["system", "light", "dark"].contains(&self.theme.as_str()) {
            self.theme = "system".into();
        }
        if !["blue", "green", "purple", "orange", "pink"].contains(&self.accent.as_str()) {
            self.accent = "blue".into();
        }
        self.suspend_minutes = self.suspend_minutes.min(24 * 60);
        self.autolock_minutes = self.autolock_minutes.clamp(1, 24 * 60);
        Ok(self)
    }
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save<T: Serialize>(path: &Path, value: &T) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(value) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}
