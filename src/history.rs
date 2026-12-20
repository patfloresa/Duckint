//! Historial: una entrada por URL (última visita + contador), guardado en %APPDATA%\Navegador\history.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ITEMS: usize = 5000;

#[derive(Serialize, Deserialize, Clone)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub ts: u64,
    pub count: u32,
}

pub struct History {
    path: PathBuf,
    items: Vec<Visit>, // la más reciente al final
    dirty: bool,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn recordable(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://") || url.starts_with("file:")
}

fn matches(v: &Visit, words: &[String]) -> bool {
    let hay = format!("{} {}", v.url, v.title).to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

fn words(q: &str) -> Vec<String> {
    q.to_lowercase().split_whitespace().map(str::to_string).collect()
}

/// "https://www.github.com/x" → "github.com/x" (para comparar con lo que se escribe).
pub fn bare(url: &str) -> &str {
    let u = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    u.strip_prefix("www.").unwrap_or(u)
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let items: Vec<Visit> = crate::store::load(&path);
        Self { path, items, dirty: false }
    }

    pub fn record(&mut self, url: &str, title: &str) {
        if !recordable(url) {
            return;
        }
        let mut v = match self.items.iter().rposition(|v| v.url == url) {
            Some(pos) => self.items.remove(pos),
            None => Visit { url: url.to_string(), title: String::new(), ts: 0, count: 0 },
        };
        v.ts = now();
        v.count = v.count.saturating_add(1);
        if !title.is_empty() {
            v.title = title.to_string();
        }
        self.items.push(v);
        if self.items.len() > MAX_ITEMS {
            let extra = self.items.len() - MAX_ITEMS;
            self.items.drain(..extra);
        }
        self.dirty = true;
    }

    pub fn set_title(&mut self, url: &str, title: &str) {
        if let Some(v) = self.items.iter_mut().rev().find(|v| v.url == url) {
            if v.title != title {
                v.title = title.to_string();
                self.dirty = true;
            }
        }
    }

    /// Búsqueda para el panel de historial (más reciente primero).
    pub fn search(&self, q: &str, limit: usize) -> Vec<&Visit> {
        let w = words(q);
        self.items.iter().rev().filter(|v| matches(v, &w)).take(limit).collect()
    }

    /// Sugerencias para la barra de direcciones: prioriza lo que empieza igual y lo más visitado.
    pub fn suggest(&self, q: &str, limit: usize) -> Vec<&Visit> {
        let w = words(q);
        if w.is_empty() {
            return Vec::new();
        }
        let ql = q.trim().to_lowercase();
        let t = now();
        let mut scored: Vec<(f64, &Visit)> = self
            .items
            .iter()
            .filter(|v| matches(v, &w))
            .map(|v| {
                let age_days = (t.saturating_sub(v.ts)) as f64 / 86_400.0;
                let mut s = (v.count as f64).ln_1p() * 2.0 - age_days.min(90.0) / 30.0;
                if bare(&v.url).starts_with(&ql) {
                    s += 10.0;
                }
                (s, v)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().take(limit).map(|(_, v)| v).collect()
    }

    /// Mezcla visitas importadas (url, título, última visita, contador). Devuelve cuántas URLs eran nuevas.
    pub fn import(&mut self, visits: impl IntoIterator<Item = Visit>) -> usize {
        let mut by_url: std::collections::HashMap<String, Visit> =
            self.items.drain(..).map(|v| (v.url.clone(), v)).collect();
        let mut added = 0;
        for v in visits.into_iter().filter(|v| recordable(&v.url)) {
            match by_url.get_mut(&v.url) {
                Some(e) => {
                    e.count = e.count.max(v.count);
                    if v.ts > e.ts {
                        e.ts = v.ts;
                        if !v.title.is_empty() {
                            e.title = v.title;
                        }
                    }
                }
                None => {
                    added += 1;
                    by_url.insert(v.url.clone(), v);
                }
            }
        }
        let mut items: Vec<Visit> = by_url.into_values().collect();
        items.sort_by_key(|v| v.ts);
        if items.len() > MAX_ITEMS {
            let extra = items.len() - MAX_ITEMS;
            items.drain(..extra);
        }
        self.items = items;
        self.dirty = true;
        added
    }

    pub fn remove(&mut self, url: &str) {
        self.items.retain(|v| v.url != url);
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.dirty = true;
    }

    pub fn flush(&mut self) {
        if self.dirty {
            crate::store::save(&self.path, &self.items);
            self.dirty = false;
        }
    }
}
