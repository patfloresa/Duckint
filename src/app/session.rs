//! Sesión guardada, historial y tareas periódicas.

use super::*;

impl App {
    pub(super) fn record_visit(&mut self, url: &str, title: &str) {
        if !self.private {
            self.history.record(url, title);
        }
    }

    pub(super) fn save_session(&self) {
        if self.private {
            return; // la ventana privada no deja sesión que restaurar
        }
        let tabs = |w: &Win| -> Vec<SessionTab> {
            w.tabs.iter().map(|t| SessionTab { url: t.live_url(), title: t.title.clone(), pinned: t.pinned }).collect()
        };
        // La ventana de trabajo va como principal; las demás, en `windows`.
        let s = Session {
            tabs: tabs(&self.w),
            active: self.w.active,
            bounds: win_bounds(&self.w.window),
            maximized: self.w.window.is_maximized(),
            windows: self
                .others
                .iter()
                .map(|o| store::SessionWin {
                    tabs: tabs(o),
                    active: o.active,
                    bounds: win_bounds(&o.window),
                    maximized: o.window.is_maximized(),
                })
                .collect(),
        };
        store::save(&self.paths.session, &s);
    }

    pub(super) fn housekeeping(&mut self) {
        let mut changed = false;
        let suspend = self.settings.suspend_minutes;
        let downloading: HashSet<u64> = self.dl_tab.values().copied().collect();
        // Con poca RAM libre en el PC se suspende antes, para que la pestaña activa no tenga que paginar.
        let free_mb = available_memory_mb();
        let low_memory = free_mb.is_some_and(|mb| mb < LOW_MEMORY_MB);
        if self.spare.is_some() && free_mb.is_some_and(|mb| mb < SPARE_MIN_FREE_MB) {
            self.spare = None; // se libera la vista de reserva; Ctrl+T creará la vista en el momento
            trace::log("poca RAM libre: se descarta la pestaña de reserva");
        } else if self.spare.is_none() && free_mb.is_some_and(|mb| mb >= SPARE_MIN_FREE_MB) {
            self.schedule_spare(Duration::from_secs(1)); // volvió a haber RAM de sobra
        }
        if suspend > 0 || low_memory {
            let normal = if suspend > 0 { Duration::from_secs(suspend * 60) } else { Duration::MAX };
            let after = if low_memory { normal.min(LOW_MEMORY_SUSPEND) } else { normal };
            // Cada ventana suspende sus pestañas de fondo; la activa de cada una queda viva.
            let mut win_changed = Vec::new();
            self.for_each_win(|app| {
                let c = app.suspend_idle(after, &downloading);
                win_changed.push(c);
                if c {
                    app.render();
                }
            });
            changed = win_changed.contains(&true);
        }
        if self.vault.is_unlocked() && self.vault.idle_for() >= Duration::from_secs(self.settings.autolock_minutes * 60) {
            self.vault.lock();
            self.for_each_win(|app| app.render()); // el candado de la bóveda está en todas las barras
        }
        self.history.flush();
        self.favicons.flush();
        if changed {
            self.save_session(); // las suspendidas guardan la página donde quedaron
        }
        // Foto del estado cada ~5 minutos (10 vueltas de 30 s).
        if trace::TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 10 == 0 {
            let total = self.all_tabs().count();
            let live = self.all_tabs().filter(|t| t.view.is_some()).count();
            trace::log(&format!(
                "estado: {} ventanas, {total} pestañas ({live} vivas, {} suspendidas), RAM libre {} MB, bloqueos de anuncios {} / {} peticiones revisadas, barra redibujada {} veces ({} KB)",
                self.others.len() + 1,
                total - live,
                available_memory_mb().unwrap_or(0),
                trace::BLOCKED.load(std::sync::atomic::Ordering::Relaxed),
                trace::CHECKED.load(std::sync::atomic::Ordering::Relaxed),
                trace::RENDERS.load(std::sync::atomic::Ordering::Relaxed),
                trace::RENDER_BYTES.load(std::sync::atomic::Ordering::Relaxed) / 1024,
            ));
        }
        self.next_tick = Instant::now() + HOUSEKEEPING_EVERY;
    }

    pub(super) fn send_history(&self, q: &str) {
        let items: Vec<Value> = self
            .history
            .search(q, 400)
            .into_iter()
            .map(|h| json!({ "url": h.url, "title": h.title, "ts": h.ts, "count": h.count }))
            .collect();
        self.ui_call(&format!("ui.historyList({})", Value::Array(items)));
    }

    pub(super) fn clear_history(&mut self) {
        self.history.clear();
        self.history.flush();
    }

    pub(super) fn clear_data(&mut self, what: ClearData) {
        if what.history {
            self.clear_history();
        }
        let r = clear_browsing_data(&self.w.toolbar, what.history, what.cookies, what.cache, what.site, self.proxy.clone());
        if r.is_err() {
            self.result("clear-data", r); // si empezó bien, el resultado llega con UserEvent::Cleared
        }
    }
}
