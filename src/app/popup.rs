//! Burbuja: mostrarla, ubicarla, esconderla y las sugerencias de la barra de direcciones.

use super::*;

impl App {
    /// Muestra la burbuja: primero manda el contenido; se hace visible cuando informa su alto (pop-size).
    pub(super) fn show_popup(&mut self, kind: PopKind, state: Value, focus: bool, anchor: Option<(f64, f64)>) {
        if self.w.panel {
            return;
        }
        if self.popup_is(PopKind::Find) && kind != PopKind::Find {
            self.find_clear();
        }
        let (w, _) = logical_size(&self.w.window);
        let (x, pw) = anchor.unwrap_or(((w - POPUP_W - 8.0).max(0.0), POPUP_W));
        self.w.popup.kind = Some(kind);
        self.w.popup.x = x;
        self.w.popup.w = pw;
        // Si pide la contraseña maestra: al centro y con el foco, lista para escribir.
        let asks_master = state["mode"] == "unlock" || (state["mode"] == "save" && state["vault"] != "unlocked");
        self.w.popup.center = asks_master;
        self.w.popup.field = None;
        self.w.popup.focus = focus || asks_master;
        self.popup_call(&format!("pop.show({state})"));
    }

    pub(super) fn place_popup(&self) {
        if self.w.popup.kind.is_none() {
            return;
        }
        let (x, y) = if self.w.popup.center {
            let (w, h) = logical_size(&self.w.window);
            (((w - self.w.popup.w) / 2.0).max(0.0), ((h - self.w.popup.h) / 2.0).max(POPUP_Y))
        } else if let Some((fx, fy, _fw, _fh)) = self.w.popup.field.filter(|f| f.0 - FIELD_GAP - self.w.popup.w >= 8.0) {
            // A la izquierda del campo, separada FIELD_GAP: no tapa lo que se escribe ni el botón de
            // enviar. Alineada con el borde superior del campo, siempre dentro de la ventana.
            let (_, h) = logical_size(&self.w.window);
            let y = (TOOLBAR_H + fy).clamp(TOOLBAR_H, (h - self.w.popup.h - 8.0).max(TOOLBAR_H));
            (fx - FIELD_GAP - self.w.popup.w, y)
        } else {
            // Sin espacio a la izquierda: como burbuja del navegador, arriba a la derecha.
            // Editar marcador: justo bajo la barra de marcadores, debajo del marcador.
            (self.w.popup.x, if self.popup_is(PopKind::Bar) { TOOLBAR_H + 2.0 } else { POPUP_Y })
        };
        let _ = self.w.popup_view.set_bounds(rect(x, y, self.w.popup.w, self.w.popup.h));
        let s = self.w.window.scale_factor();
        round_view(&self.w.popup_view, self.w.popup.w * s, self.w.popup.h * s, 10.0 * s);
    }

    pub(super) fn popup_sized(&mut self, h: f64) {
        if self.w.popup.kind.is_none() || self.w.panel {
            return;
        }
        self.w.popup.h = h.clamp(30.0, 560.0);
        self.place_popup();
        let _ = self.w.popup_view.set_visible(true);
        raise(&self.w.popup_view); // las pestañas nuevas quedan encima; la burbuja vuelve al frente
        if self.w.popup.focus {
            let _ = self.w.popup_view.focus();
            self.popup_call("pop.focusInput()"); // el foco nativo llega después del focus() de la página
        }
    }

    pub(super) fn hide_popup(&mut self) {
        if let Some(kind) = self.w.popup.kind.take() {
            let _ = self.w.popup_view.set_visible(false);
            if kind == PopKind::Find {
                self.find_clear(); // quita los resaltados de la página
            }
        }
    }

    /// Burbuja bajo la barra de marcadores, alineada con el elemento en `x` y siempre dentro de la ventana.
    pub(super) fn bar_popup(&mut self, state: Value, x: f64) {
        let (w, _) = logical_size(&self.w.window);
        let x = x.clamp(8.0, (w - BM_POPUP_W - 8.0).max(8.0));
        self.w.open_folder = None;
        self.show_popup(PopKind::Bar, state, true, Some((x, BM_POPUP_W)));
    }

    pub(super) fn popup_call(&self, js: &str) {
        let _ = self.w.popup_view.evaluate_script(&format!("window.pop && {js}"));
    }

    pub(super) fn pop_result(&self, r: &Result<(), String>) {
        let payload = json!({ "ok": r.is_ok(), "error": r.as_ref().err() });
        self.popup_call(&format!("pop.result({payload})"));
    }

    pub(super) fn suggest(&mut self, q: &str, x: f64, w: f64) {
        let q = q.trim();
        if q.is_empty() {
            if self.popup_is(PopKind::Suggest) {
                self.hide_popup();
            }
            self.ui_call("ui.suggestions([])");
            return;
        }
        let first_url = normalize(q, self.settings.search_template());
        let is_search = first_url != q && !first_url.ends_with(&format!("://{q}"));
        let mut items = vec![json!({
            "kind": "s",
            "url": first_url,
            "title": if is_search { format!("Buscar «{q}» en {}", self.settings.search_name()) } else { format!("Ir a {q}") },
        })];
        let mut seen: HashSet<String> = HashSet::new();
        let ql = q.to_lowercase();
        for b in self.bookmarks.iter().filter(|b| format!("{} {}", b.url, b.title).to_lowercase().contains(&ql)).take(3) {
            if seen.insert(b.url.clone()) {
                items.push(json!({ "kind": "b", "url": b.url, "title": b.title }));
            }
        }
        for h in self.history.suggest(q, 8) {
            if items.len() >= 8 {
                break;
            }
            if seen.insert(h.url.clone()) {
                items.push(json!({ "kind": "h", "url": h.url, "title": h.title }));
            }
        }
        let list = Value::Array(items);
        self.ui_call(&format!("ui.suggestions({list})"));
        self.show_popup(PopKind::Suggest, json!({ "mode": "suggest", "items": list, "sel": 0 }), false, Some((x, w)));
    }

    pub(super) fn popup_is(&self, kind: PopKind) -> bool {
        self.w.popup.kind == Some(kind)
    }

    /// Cerrada por el usuario (× o Esc): el foco vuelve a la página.
    pub(super) fn close_popup(&mut self) {
        if self.popup_is(PopKind::Save) {
            if let Some(p) = self.pending.take() {
                self.dismissed.insert(p.origin.clone());
            }
        }
        self.hide_popup();
        self.focus_page();
    }

    pub(super) fn focus_page(&self) {
        if let Some(view) = self.active_view() {
            let _ = view.focus();
        }
    }

    pub(super) fn toggle_menu(&mut self) {
        if self.popup_is(PopKind::Menu) {
            return self.hide_popup();
        }
        let (w, _) = logical_size(&self.w.window);
        let state = json!({ "mode": "menu", "vault": self.vault_state() });
        self.show_popup(PopKind::Menu, state, false, Some(((w - 248.0).max(0.0), 240.0)));
    }

    /// El panel de la barra (contraseñas, historial, configuración…) se abrió o se cerró.
    pub(super) fn set_panel(&mut self, open: bool) {
        self.w.panel = open;
        if open {
            self.hide_popup();
        }
        self.layout();
        if !open {
            self.focus_page();
        }
    }

    pub(super) fn open_panel(&mut self, name: &str) {
        if name == "downloads" {
            // Descargas: burbuja sobre la página (no el panel que tapa todo). Otro clic la cierra.
            return self.toggle_downloads();
        }
        self.hide_popup();
        if name == "passwords" && !self.vault.is_unlocked() {
            let create = !self.vault.exists();
            self.show_popup(PopKind::Fill, json!({ "mode": "unlock", "create": create, "after": "passwords" }), true, None);
        } else {
            self.ui_call(&format!("ui.openPanel({})", json!(name)));
        }
    }
}
