//! Lista de descargas y su burbuja.

use super::*;

impl App {
    pub(super) fn toggle_downloads(&mut self) {
        if self.popup_is(PopKind::Downloads) {
            self.hide_popup();
            return;
        }
        let (w, _) = logical_size(&self.w.window);
        let state = self.downloads_state();
        self.show_popup(PopKind::Downloads, state, false, Some(((w - DL_POPUP_W - 8.0).max(0.0), DL_POPUP_W)));
    }

    pub(super) fn downloads_state(&self) -> Value {
        json!({
            "mode": "downloads",
            "downloads": self.downloads.iter().take(100).collect::<Vec<_>>(),
            "dlDir": self.dl_hook.dir.borrow().display().to_string(),
        })
    }

    /// Si WebView2 no avisó un cambio (terminó, falló, avanzó), se aplica como si lo hubiera hecho.
    pub(super) fn poll_downloads(&mut self) {
        for (id, state, received, total) in downloads::poll(&self.dl_hook.ops) {
            let Some(d) = self.downloads.iter().find(|d| d.id == id) else { continue };
            let tab = self.dl_tab.get(&id).copied().unwrap_or(0);
            if d.state != state {
                trace::log(&format!("descarga {id}: cambio de estado sin evento ({} -> {state})", d.state));
                self.on_download(tab, DlEvent::State { id, state, received });
            } else if d.received != received {
                self.on_download(tab, DlEvent::Progress { id, received, total });
            }
        }
    }

    pub(super) fn on_download(&mut self, tab: u64, e: DlEvent) {
        match &e {
            DlEvent::Ask { id } => trace::log(&format!("descarga {id}: pide carpeta (pestaña id={tab})")),
            DlEvent::Started { id, path, total, .. } => trace::log(&format!("descarga {id}: empieza {path} ({total} bytes)")),
            DlEvent::State { id, state, received } => trace::log(&format!("descarga {id}: {state} ({received} bytes)")),
            DlEvent::Progress { .. } => {}
        }
        match e {
            DlEvent::Ask { id } => {
                // "Guardar como" en la última carpeta usada; cancelar el diálogo cancela la descarga.
                use tao::platform::windows::WindowExtWindows;
                let owner = windows::Win32::Foundation::HWND(self.w.window.hwnd() as _);
                let dir = downloads::resolve(&self.dl_hook, id, owner, self.proxy.clone(), tab, |tab, e| UserEvent::Dl(tab, e));
                if let Some(dir) = dir {
                    if !self.private {
                        store::save(&self.paths.dl_dir, &dir.display().to_string());
                    }
                }
            }
            DlEvent::Started { id, url, path, total } => {
                let name = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("descarga")
                    .to_string();
                self.dl_tab.insert(id, tab);
                self.downloads.insert(
                    0,
                    Download { id, url, path, name: name.clone(), received: 0, total, state: "progress".into(), started: history::now() },
                );
                if !matches!(self.w.popup.kind, Some(PopKind::Fill | PopKind::Save)) {
                    self.show_popup(PopKind::Download, json!({ "mode": "download", "name": name }), false, None);
                }
                self.render();
            }
            DlEvent::Progress { id, received, total } => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    d.received = received;
                    if total > 0 {
                        d.total = total;
                    }
                }
                if self.dl_ui_at.elapsed() >= Duration::from_millis(300) {
                    self.dl_ui_at = Instant::now();
                    self.render();
                }
            }
            DlEvent::State { id, state, received } => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    d.state = state.into();
                    d.received = received;
                    if state == "done" && d.total <= 0 {
                        d.total = received;
                    }
                }
                if matches!(state, "done" | "failed" | "canceled") {
                    self.dl_hook.ops.borrow_mut().remove(&id);
                    self.dl_tab.remove(&id);
                    self.save_downloads();
                }
                self.render();
            }
        }
    }

    pub(super) fn save_downloads(&self) {
        let done: Vec<&Download> = self.downloads.iter().take(100).collect();
        store::save(&self.paths.downloads, &done);
    }

    pub(super) fn open_downloads_dir(&self) {
        downloads::open_file(&self.dl_hook.dir.borrow().display().to_string());
    }

    /// Abre el archivo (`open`) o lo muestra en su carpeta; si ya no está, abre la carpeta de descargas.
    pub(super) fn show_download(&self, id: u64, open: bool) {
        let Some(d) = self.downloads.iter().find(|d| d.id == id) else { return };
        // Ejecutables y scripts (.exe, .bat, .ps1, .lnk…) no se lanzan: se muestran en la carpeta.
        if open && d.state == "done" && !guard::runnable_file(&d.path) {
            downloads::open_file(&d.path);
        } else if std::path::Path::new(&d.path).exists() {
            downloads::show_in_folder(&d.path);
        } else {
            self.open_downloads_dir();
        }
    }

    pub(super) fn remove_download(&mut self, id: u64) {
        downloads::control(&self.dl_hook.ops, id, "cancel");
        self.downloads.retain(|d| d.id != id);
        self.save_downloads();
        self.render();
    }

    pub(super) fn clear_downloads(&mut self) {
        self.downloads.retain(|d| d.state == "progress" || d.state == "paused");
        self.save_downloads();
        self.render();
    }
}
