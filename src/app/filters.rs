//! Encendido del bloqueador de anuncios y su enganche a las pestañas.

use super::*;

impl App {
    /// Bloqueo de anuncios: arma el motor con las listas guardadas y las renueva si están viejas.
    pub(super) fn start_adblock(&mut self) {
        let local = self.paths.local_main.clone();
        if adblock::installed(&local) {
            self.build_adblock();
        }
        if adblock::stale(&local) {
            let p = self.proxy.clone();
            adblock::download(&local, move |r| {
                let _ = p.send_event(UserEvent::AdblockLists(r));
            });
        }
        // Las pestañas ya abiertas también se filtran (las nuevas se enganchan al crearse).
        for i in 0..self.w.tabs.len() {
            self.hook_adblock(i);
        }
    }

    pub(super) fn build_adblock(&self) {
        let (local, p) = (self.paths.local_main.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let _ = p.send_event(UserEvent::AdblockEngine(adblock::build(&local)));
        });
    }

    pub(super) fn hook_adblock(&mut self, i: usize) {
        let t = &self.w.tabs[i];
        if !self.settings.adblock || self.adblock_hooked.contains(&t.id) {
            return;
        }
        if let Some(v) = &t.view {
            adblock::hook(&v.webview(), self.adblock.clone());
            self.adblock_hooked.insert(t.id);
        }
    }
}
