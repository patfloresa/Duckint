//! Tema claro u oscuro de la ventana y las páginas.

use super::*;

pub(super) fn wry_theme(t: &str) -> wry::Theme {
    match t {
        "light" => wry::Theme::Light,
        "dark" => wry::Theme::Dark,
        _ => wry::Theme::Auto,
    }
}

/// Color de fondo según el tema elegido ("system" sigue el modo claro/oscuro de Windows).
pub(super) fn theme_bg(t: &str, window: &Window) -> (u8, u8, u8, u8) {
    let dark = match t {
        "dark" => true,
        "light" => false,
        _ => window.theme() == tao::window::Theme::Dark,
    };
    if dark { (0x1f, 0x21, 0x25, 255) } else { (255, 255, 255, 255) }
}

pub(super) fn tao_theme(t: &str) -> Option<tao::window::Theme> {
    match t {
        "light" => Some(tao::window::Theme::Light),
        "dark" => Some(tao::window::Theme::Dark),
        _ => None,
    }
}

impl App {
    /// Tema en todas las ventanas.
    pub(super) fn apply_theme(&mut self) {
        self.for_each_win(|app| app.apply_theme_win());
    }

    pub(super) fn apply_theme_win(&self) {
        let t = &self.settings.theme;
        // El esquema de color es del perfil: aplica a barra, burbuja y páginas que respetan prefers-color-scheme.
        let _ = self.w.toolbar.set_theme(wry_theme(t));
        let _ = self.w.popup_view.set_theme(wry_theme(t));
        self.w.window.set_theme(tao_theme(t));
        let bg = self.bg_color();
        self.w.window.set_background_color(Some(bg));
        for v in self.w.tabs.iter().filter_map(|t| t.view.as_ref()) {
            let _ = v.set_theme(wry_theme(t));
            let _ = v.set_background_color(bg);
        }
    }

    /// Fondo de la ventana y de las vistas mientras la página no pinta (evita el destello blanco).
    pub(super) fn bg_color(&self) -> (u8, u8, u8, u8) {
        theme_bg(&self.settings.theme, &self.w.window)
    }
}
