//! Zoom por sitio.

use super::*;

/// Niveles de zoom de Ctrl+± (los de Chrome).
pub(super) const ZOOM_STEPS: &[f64] = &[0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

/// Factor de zoom siguiente/anterior en la escala de Ctrl+±.
pub(super) fn zoom_step(cur: f64, dir: i64) -> f64 {
    match dir {
        0 => 1.0,
        d if d > 0 => ZOOM_STEPS.iter().copied().find(|z| *z > cur + 0.001).unwrap_or(cur),
        _ => ZOOM_STEPS.iter().rev().copied().find(|z| *z < cur - 0.001).unwrap_or(cur),
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::zoom_step;

    #[test]
    fn pasos_de_zoom() {
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.0, -1), 0.9);
        assert_eq!(zoom_step(1.25, 0), 1.0);
        assert_eq!(zoom_step(5.0, 1), 5.0);
        assert_eq!(zoom_step(1.13, 1), 1.25); // zoom libre (Ctrl+rueda) salta al siguiente nivel
    }
}

impl App {
    /// Aplica el zoom guardado para el sitio de la pestaña (si cambió de sitio o se recreó la vista).
    /// Un cambio hecho por código no dispara ZoomFactorChanged: el estado se actualiza aquí.
    pub(super) fn apply_site_zoom(&mut self, i: usize) {
        let want = favicons::key(&self.w.tabs[i].live_url()).and_then(|h| self.zooms.get(&h).copied()).unwrap_or(1.0);
        let t = &mut self.w.tabs[i];
        if (t.zoom - want).abs() > 0.001 {
            if let Some(v) = &t.view {
                if v.zoom(want).is_ok() {
                    t.zoom = want;
                }
            }
        }
    }

    /// El usuario cambió el zoom (Ctrl+rueda, Ctrl+±, Ctrl+0 o el botón): se recuerda para el sitio.
    pub(super) fn on_zoom(&mut self, tab: u64, factor: f64) {
        let Some(i) = self.tab_idx(tab) else { return };
        let t = &mut self.w.tabs[i];
        t.zoom = factor;
        if let Some(host) = favicons::key(&t.live_url()) {
            if (factor - 1.0).abs() < 0.001 {
                self.zooms.remove(&host);
            } else {
                self.zooms.insert(host, (factor * 100.0).round() / 100.0);
            }
            store::save(&self.paths.zoom, &self.zooms);
        }
        if i == self.w.active {
            self.render();
        }
    }

    pub(super) fn zoom_active(&mut self, dir: i64) {
        let Some(t) = self.w.tabs.get(self.w.active) else { return };
        let (id, z) = (t.id, zoom_step(t.zoom, dir));
        if t.view.as_ref().is_some_and(|v| v.zoom(z).is_ok()) {
            self.on_zoom(id, z);
        }
    }
}
