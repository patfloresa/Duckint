//! Guardar y aplicar la configuración.

use super::*;

impl App {
    pub(super) fn set_settings(&mut self, new: Value) {
        let r = serde_json::from_value::<Settings>(new).map_err(|e| e.to_string()).and_then(Settings::sanitized);
        let r = r.map(|s| self.apply_settings(s));
        self.result("settings", r);
    }

    fn apply_settings(&mut self, s: Settings) {
        let (was, now) = (self.settings.adblock, s.adblock);
        if s.antitrack != self.settings.antitrack {
            self.antitrack.store(s.antitrack, std::sync::atomic::Ordering::Relaxed);
            for v in self.all_tabs().filter_map(|t| t.view.as_ref()) {
                privacy::set_level(&v.webview(), s.antitrack);
            }
        }
        self.settings = s;
        // La vista de reserva se armó con la configuración anterior (tema, filtros): se rehace.
        self.spare = None;
        self.schedule_spare(Duration::from_secs(1));
        store::save(&self.paths.settings, &self.settings);
        self.apply_theme();
        if now && !was {
            self.start_adblock();
        } else if was && !now {
            *self.adblock.borrow_mut() = None; // los filtros quedan, pero dejan pasar todo
        }
    }
}
