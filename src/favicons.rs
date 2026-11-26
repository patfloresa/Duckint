//! Íconos de los sitios (favicons), por host, guardados como data URL PNG en favicons.json.
//! WebView2 avisa con FaviconChanged y entrega la imagen ya decodificada con GetFavicon (PNG).

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::collections::HashMap;
use std::path::PathBuf;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, FaviconChangedEventHandler, GetFaviconCompletedHandler};
use windows::core::{Interface, PWSTR};
use windows::Win32::System::Com::IStream;

const MAX_PNG: usize = 48 * 1024;
const MAX_HOSTS: usize = 2000;

pub struct Favicons {
    path: PathBuf,
    map: HashMap<String, String>,
    dirty: bool,
}

/// Host con el que se indexa un ícono ("www." se ignora).
pub fn key(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let h = u.host_str()?.to_ascii_lowercase();
    Some(h.strip_prefix("www.").map(str::to_string).unwrap_or(h))
}

impl Favicons {
    pub fn load(path: PathBuf) -> Self {
        let map: HashMap<String, String> = crate::store::load(&path);
        Self { path, map, dirty: false }
    }

    pub fn get(&self, url: &str) -> Option<&str> {
        key(url).and_then(|k| self.map.get(&k)).map(String::as_str).filter(|d| !d.is_empty())
    }

    /// Guarda el PNG del sitio. Devuelve true si cambió.
    pub fn set(&mut self, url: &str, png: &[u8]) -> bool {
        let Some(k) = key(url) else { return false };
        if png.len() < 8 || png.len() > MAX_PNG || &png[1..4] != b"PNG" {
            return false;
        }
        let data = format!("data:image/png;base64,{}", B64.encode(png));
        if self.map.get(&k) == Some(&data) {
            return false;
        }
        if self.map.len() >= MAX_HOSTS && !self.map.contains_key(&k) {
            return false;
        }
        self.map.insert(k, data);
        self.dirty = true;
        true
    }

    /// Marca un host como "buscado y sin ícono" (cadena vacía) para no reintentarlo en cada arranque.
    pub fn mark_missing(&mut self, host: &str) {
        if !self.map.contains_key(host) {
            self.map.insert(host.to_string(), String::new());
            self.dirty = true;
        }
    }

    pub fn has(&self, url: &str) -> bool {
        key(url).is_some_and(|k| self.map.contains_key(&k))
    }

    pub fn flush(&mut self) {
        if self.dirty {
            crate::store::save(&self.path, &self.map);
            self.dirty = false;
        }
    }
}

/// Engancha FaviconChanged de una vista: lee el ícono como PNG y lo manda al bucle principal.
pub fn hook<E: 'static>(
    webview: &ICoreWebView2,
    proxy: EventLoopProxy<E>,
    tab: u64,
    make: fn(u64, String, Vec<u8>) -> E,
) {
    let Ok(wv15) = webview.cast::<ICoreWebView2_15>() else { return };
    let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
        let Some(sender) = sender else { return Ok(()) };
        let Ok(wv) = sender.cast::<ICoreWebView2_15>() else { return Ok(()) };
        let url = unsafe {
            let mut p = PWSTR::null();
            sender.Source(&mut p).map(|_| take_pwstr(p)).unwrap_or_default()
        };
        let proxy = proxy.clone();
        let done = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
            if hr.is_ok() {
                if let Some(png) = stream.and_then(|s| read_stream(&s)) {
                    let _ = proxy.send_event(make(tab, url, png));
                }
            }
            Ok(())
        }));
        unsafe {
            let _ = wv.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done);
        }
        Ok(())
    }));
    let mut tok = 0i64;
    unsafe {
        let _ = wv15.add_FaviconChanged(&handler, &mut tok);
    }
}

fn read_stream(s: &IStream) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut n = 0u32;
        let hr = unsafe { s.Read(buf.as_mut_ptr() as _, buf.len() as u32, Some(&mut n)) };
        if hr.is_err() {
            return None;
        }
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
        if out.len() > MAX_PNG {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}
