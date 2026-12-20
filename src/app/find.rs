//! Buscar en la página (Ctrl+F).

use super::*;

impl App {
    pub(super) fn find_open(&mut self) {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return };
        if tab.view.is_none() || tab.url == NEW_TAB {
            return;
        }
        if self.popup_is(PopKind::Find) {
            self.popup_call("pop.focusInput()");
            let _ = self.w.popup_view.focus();
            return;
        }
        let state = json!({ "mode": "find", "q": self.find_q });
        self.show_popup(PopKind::Find, state, true, None);
    }

    pub(super) fn find_clear(&self) {
        self.eval_active("window.__navFind && window.__navFind('', 0)");
    }

    pub(super) fn find(&mut self, q: String, dir: i64) {
        self.find_q = q;
        self.eval_active(&format!("window.__navFind && window.__navFind({}, {})", json!(self.find_q), dir.clamp(-1, 1)));
    }
}
