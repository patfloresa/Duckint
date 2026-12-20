//! Pestañas entre ventanas: sacar una a una ventana nueva y acoplarla a otra.

use super::*;
use tao::platform::windows::WindowExtWindows;

/// Alto (lógico) donde una ventana recibe pestañas: la franja de pestañas y la barra de direcciones.
const DOCK_H: f64 = 74.0;

impl App {
    /// Punto de la ventana de trabajo (píxeles físicos) llevado a la pantalla.
    fn to_screen(&self, x: f64, y: f64) -> (i32, i32) {
        let p = self.w.window.inner_position().unwrap_or_default();
        (p.x + x.round() as i32, p.y + y.round() as i32)
    }

    /// Otra ventana cuya barra está a la vista en ese punto de la pantalla, y la `x` lógica dentro de
    /// ella. Solo las de este proceso: las privadas tienen otro perfil y no pueden recibir la pestaña.
    fn dock_target(&self, x: i32, y: i32) -> Option<(usize, f64)> {
        let hwnd = window_at(x, y)?;
        let i = self.others.iter().position(|o| o.window.hwnd() as isize == hwnd && o.fullscreen.is_none())?;
        let win = &self.others[i].window;
        let (p, s) = (win.inner_position().ok()?, win.scale_factor());
        let (x, y) = (f64::from(x - p.x) / s, f64::from(y - p.y) / s);
        (0.0..DOCK_H).contains(&y).then_some((i, x))
    }

    /// Se arrastra una pestaña fuera de su barra: la ventana bajo el cursor muestra dónde entraría.
    pub(super) fn tear_over(&mut self, x: f64, y: f64) {
        let (x, y) = self.to_screen(x, y);
        let target = self.dock_target(x, y);
        self.show_dock_hint(target);
    }

    fn show_dock_hint(&mut self, target: Option<(usize, f64)>) {
        let now = target.map(|(i, _)| self.others[i].window.id());
        if self.dock_hint != now {
            if let Some(o) = self.others.iter().find(|o| Some(o.window.id()) == self.dock_hint) {
                let _ = o.toolbar.evaluate_script("window.ui && ui.dockHint(null)");
            }
            self.dock_hint = now;
        }
        if let Some((i, x)) = target {
            let _ = self.others[i].toolbar.evaluate_script(&format!("window.ui && ui.dockHint({x})"));
        }
    }

    /// Pestaña soltada fuera de su barra: se resuelve al terminar el evento (tear_off).
    pub(super) fn ask_tear(&mut self, id: u64, x: f64, y: f64) {
        if self.tab_idx(id).is_some() {
            let (x, y) = self.to_screen(x, y);
            self.tear = Some(Tear { tab: id, x, y });
        }
    }

    /// Sobre la barra de otra ventana, se acopla a ella. En otro lado, se muda viva (sin recargar) a
    /// una ventana nueva donde se soltó; si era la única de su ventana, se mueve la ventana entera.
    pub(super) fn tear_off(&mut self, target: &EventLoopWindowTarget<UserEvent>, t: Tear) {
        if !self.select_tab_win(t.tab) {
            return;
        }
        self.show_dock_hint(None);
        if let Some((i, x)) = self.dock_target(t.x, t.y) {
            // Esa barra sabe dónde están sus pestañas: responde con el lugar (dock-tab).
            let _ = self.others[i].toolbar.evaluate_script(&format!("window.ui && ui.dock({}, {x})", t.tab));
            return;
        }
        let scale = self.w.window.scale_factor();
        // La ventana nueva queda con la pestaña bajo el cursor, como si se la tuviera tomada.
        let (x, y) = (t.x - (120.0 * scale) as i32, t.y - (14.0 * scale) as i32);
        if self.w.tabs.len() == 1 {
            if self.w.window.is_maximized() {
                self.w.window.set_maximized(false);
            }
            self.w.window.set_outer_position(tao::dpi::PhysicalPosition::new(x, y));
            return;
        }
        let size = self.w.window.inner_size();
        let (w, h) = if self.w.window.is_maximized() {
            ((1280.0 * scale) as u32, (820.0 * scale) as u32)
        } else {
            (size.width, size.height)
        };
        let Some(mut tab) = self.detach_tab(t.tab) else { return };
        self.save_session();
        let win = build_win(target, &mut self.ctx, &self.opts, &self.settings, &self.proxy, self.private, Some((x, y, w, h)), false);
        trace::log(&format!("pestaña id={} a ventana nueva (viva={})", tab.id, tab.view.is_some()));
        let prev = std::mem::replace(&mut self.w, win);
        self.others.push(prev);
        self.adopt(&mut tab);
        self.w.tabs.push(tab);
        self.w.active = 0;
        self.focused = self.w.window.id();
        self.apply_theme_win();
        self.activate(0);
        self.layout();
        self.w.window.set_focus();
    }

    /// Trae a la ventana de trabajo, en el lugar `to`, una pestaña viva de otra ventana. Si era la
    /// única que tenía, la otra ventana se cierra.
    pub(super) fn dock_tab(&mut self, id: u64, to: usize) {
        let target = self.w.window.id();
        if self.tab_idx(id).is_some() || !self.select_tab_win(id) {
            return;
        }
        let source = self.w.window.id();
        let tab = self.detach_tab(id);
        let emptied = self.w.tabs.is_empty();
        self.select_win(target);
        let Some(mut tab) = tab else { return };
        trace::log(&format!("pestaña id={id} acoplada a otra ventana (viva={})", tab.view.is_some()));
        self.adopt(&mut tab);
        let to = to.min(self.w.tabs.len());
        self.w.tabs.insert(to, tab);
        if to <= self.w.active {
            self.w.active += 1; // la que estaba activa se corrió un lugar
        }
        if emptied {
            if let Some(i) = self.others.iter().position(|o| o.window.id() == source) {
                let old = self.others.remove(i);
                self.drop_win(old);
            }
        }
        self.focused = target;
        self.activate(to);
        self.w.window.set_focus();
    }

    /// Pasa la vista de una pestaña a la ventana de trabajo. Si no se puede, se recargará desde su URL.
    fn adopt(&mut self, tab: &mut Tab) {
        let Some(v) = &tab.view else { return };
        if v.reparent(self.w.window.hwnd() as isize).is_err() {
            tab.url = tab.live_url();
            tab.view = None;
            self.adblock_hooked.remove(&tab.id);
        }
    }
}
