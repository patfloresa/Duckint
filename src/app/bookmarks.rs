//! Marcadores.

use super::*;

impl App {
    pub(super) fn toggle_bookmark(&mut self) {
        let url = self.current_url();
        if url.is_empty() || url == NEW_TAB {
            return;
        }
        let key = bm_key(&url);
        if self.is_bookmarked(&url) {
            self.bookmarks.retain(|b| bm_key(&b.url) != key);
        } else {
            let title = self.w.tabs[self.w.active].title.clone();
            let url = clean_url(&url);
            self.bookmarks.push(Bookmark { title: if title.is_empty() { url.clone() } else { title }, url, folder: String::new() });
        }
        store::save(&self.paths.bookmarks, &self.bookmarks);
        self.render();
    }

    pub(super) fn is_bookmarked(&self, url: &str) -> bool {
        let key = bm_key(url);
        self.bookmarks.iter().any(|b| bm_key(&b.url) == key)
    }

    /// Marcador guardado mientras la página cargaba (título = URL): toma el título real cuando llega.
    pub(super) fn fix_bookmark_title(&mut self, url: &str, title: &str) {
        if title.is_empty() {
            return;
        }
        let key = bm_key(url);
        let mut changed = false;
        for b in self.bookmarks.iter_mut().filter(|b| bm_key(&b.url) == key) {
            if b.title == b.url || b.title.is_empty() || !b.title.contains(' ') && b.url.contains(b.title.as_str()) {
                b.title = title.to_string();
                changed = true;
            }
        }
        if changed {
            store::save(&self.paths.bookmarks, &self.bookmarks);
        }
    }

    pub(super) fn remove_bookmark(&mut self, url: &str) {
        self.bookmarks.retain(|b| b.url != url);
        store::save(&self.paths.bookmarks, &self.bookmarks);
        self.render();
    }

    /// Renombrar y/o cambiar la URL. La URL nueva solo puede ser http(s), como las demás que abre.
    pub(super) fn edit_bookmark(&mut self, old: &str, title: &str, new_url: &str, folder: Option<String>) {
        let (title, new_url) = (title.trim(), new_url.trim());
        let new_url = if new_url.contains("://") { new_url.to_string() } else { format!("https://{new_url}") };
        if !guard::web_url(&new_url) {
            return;
        }
        // Sin carpeta no cambia; una inexistente no se acepta.
        let folder = folder.filter(|f| f.is_empty() || self.folders.contains(f));
        if let Some(b) = self.bookmarks.iter_mut().find(|b| b.url == old) {
            b.title = if title.is_empty() { new_url.clone() } else { title.to_string() };
            b.url = new_url;
            if let Some(f) = folder {
                b.folder = f;
            }
            store::save(&self.paths.bookmarks, &self.bookmarks);
        }
        if self.popup_is(PopKind::Bar) {
            self.hide_popup();
        }
        self.render();
    }

    /// Clic derecho en un marcador (barra o carpeta abierta): burbuja de edición.
    pub(super) fn bookmark_editor(&mut self, url: &str, x: Option<f64>) {
        let Some(b) = self.bookmarks.iter().find(|b| b.url == url) else { return };
        let state = json!({ "mode": "bmedit", "url": b.url, "title": b.title, "folder": b.folder, "folders": self.folders });
        self.bar_popup(state, x.unwrap_or(self.w.popup.x));
    }

    pub(super) fn open_folder(&mut self, name: String, x: Option<f64>) {
        if !self.folders.contains(&name) {
            return;
        }
        // Segundo clic en la misma carpeta: se cierra.
        if self.popup_is(PopKind::Bar) && self.w.open_folder.as_deref() == Some(name.as_str()) {
            return self.hide_popup();
        }
        let items: Vec<Value> = self
            .bookmarks
            .iter()
            .filter(|b| b.folder == name)
            .map(|b| json!({ "title": b.title, "url": b.url, "icon": self.favicons.get(&b.url) }))
            .collect();
        let state = json!({ "mode": "folder", "name": name, "items": items });
        self.bar_popup(state, x.unwrap_or(self.w.popup.x));
        self.w.open_folder = Some(name);
    }

    /// Burbuja con un campo: nombre de una carpeta nueva, o el nuevo nombre de `old`.
    pub(super) fn folder_editor(&mut self, old: &str, x: Option<f64>) {
        let state = json!({ "mode": "foldername", "old": old });
        self.bar_popup(state, x.unwrap_or(self.w.popup.x));
    }

    pub(super) fn save_folder(&mut self, old: &str, name: &str) {
        let name: String = name.trim().chars().take(60).collect();
        if name.is_empty() {
            return self.pop_result(&Err("Ponle un nombre a la carpeta".into()));
        }
        if name != old && self.folders.contains(&name) {
            return self.pop_result(&Err("Ya hay una carpeta con ese nombre".into()));
        }
        if old.is_empty() {
            self.folders.push(name);
        } else if let Some(f) = self.folders.iter_mut().find(|f| *f == old) {
            *f = name.clone();
            for b in self.bookmarks.iter_mut().filter(|b| b.folder == old) {
                b.folder = name.clone();
            }
            store::save(&self.paths.bookmarks, &self.bookmarks);
        }
        store::save(&self.paths.folders, &self.folders);
        self.hide_popup();
        self.render();
    }

    /// Los marcadores no se pierden: vuelven sueltos a la barra.
    pub(super) fn delete_folder(&mut self, name: &str) {
        self.folders.retain(|f| f != name);
        for b in self.bookmarks.iter_mut().filter(|b| b.folder == name) {
            b.folder.clear();
        }
        store::save(&self.paths.folders, &self.folders);
        store::save(&self.paths.bookmarks, &self.bookmarks);
        self.hide_popup();
        self.render();
    }
}
