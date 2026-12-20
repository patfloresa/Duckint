//! Estado que se manda a la barra.

use super::*;

impl App {
    pub(super) fn result(&self, action: &str, r: Result<(), String>) {
        self.render(); // primero el estado nuevo, luego el resultado
        let payload = json!({ "action": action, "ok": r.is_ok(), "error": r.err() });
        self.ui_call(&format!("ui.result({payload})"));
    }

    pub(super) fn render(&self) {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return };
        let url = self.current_url();
        let origin = origin_of(&url);
        let tabs: Vec<Value> = self
            .w
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "id": t.id, "title": t.title, "url": t.url, "active": i == self.w.active,
                    "pinned": t.pinned, "icon": self.favicons.get(&t.url), "suspended": t.view.is_none() && i != self.w.active, "loading": t.loading,
                })
            })
            .collect();
        let engines: Vec<Value> = store::ENGINES.iter().map(|e| json!({ "id": e.0, "name": e.1 })).collect();
        let state = json!({
            "tabs": tabs,
            "url": if tab.url == NEW_TAB { String::new() } else { url.clone() },
            "bookmarked": self.is_bookmarked(&url),
            "bookmarks": self.bookmarks.iter().map(|b| json!({ "title": b.title, "url": b.url, "folder": b.folder, "icon": self.favicons.get(&b.url) })).collect::<Vec<_>>(),
            "folders": self.folders,
            "vault": self.vault_state(),
            "creds": self.creds_for(&origin),
            "downloads": self.downloads.iter().take(100).collect::<Vec<_>>(),
            "dlDir": self.dl_hook.dir.borrow().display().to_string(),
            "settings": self.settings,
            "maximized": self.w.maximized,
            "engines": engines,
            "browsers": import::installed().iter().map(|s| json!({ "id": s.id, "name": s.name, "page": s.passwords_page })).collect::<Vec<_>>(),
            "private": self.private,
            "zoom": tab.zoom,
            "neverSave": self.never_save,
        });
        let js = format!("ui.render({state})");
        trace::RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        trace::RENDER_BYTES.fetch_add(js.len() as u64, std::sync::atomic::Ordering::Relaxed);
        self.ui_call(&js);
        self.popup_call(&format!("pop.accent({})", json!(self.settings.accent)));
        // Burbuja de descargas abierta: se refresca con el progreso.
        if self.popup_is(PopKind::Downloads) {
            self.popup_call(&format!("pop.update({})", self.downloads_state()));
        }
    }

    pub(super) fn ui_call(&self, js: &str) {
        let _ = self.w.toolbar.evaluate_script(&format!("window.ui && {js}"));
    }
}
