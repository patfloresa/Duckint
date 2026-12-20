//! La interfaz, armada al compilar con los componentes de `src/ui/` (sin herramientas de JS).
//!
//! Cada página es la lista de sus partes. Los `.js` de una página comparten el mismo ámbito y corren
//! en el orden de la lista: una parte puede usar en su primer nivel solo lo que está antes que ella.

macro_rules! js {
    ($($file:literal),* $(,)?) => { concat!("(() => {\n", $(include_str!(concat!("ui/", $file)), "\n"),*, "})();\n") };
}

macro_rules! page {
    (css: [$($css:literal),* $(,)?], body: $body:literal, js: [$($js:literal),* $(,)?] $(,)?) => {
        concat!(
            "<!doctype html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n<style>\n",
            $(include_str!(concat!("ui/", $css)), "\n"),*,
            "</style>\n</head>\n<body>\n",
            include_str!(concat!("ui/", $body)),
            "\n<script>\n", js!($($js),*), "</script>\n</body>\n</html>\n"
        )
    };
}

/// Barra: pestañas, direcciones, marcadores y los paneles que tapan la página.
pub(crate) const TOOLBAR_HTML: &str = page! {
    css: [
        "shared/theme.css",
        "toolbar/css/base.css",
        "toolbar/css/tabs.css",
        "toolbar/css/window.css",
        "toolbar/css/address.css",
        "toolbar/css/grips.css",
        "toolbar/css/nav.css",
        "toolbar/css/bookmark-bar.css",
        "toolbar/css/panels.css",
    ],
    body: "toolbar/body.html",
    js: [
        "shared/dom.js",
        "shared/accent.js",
        "shared/sites.js",
        "toolbar/state.js",
        "toolbar/render.js",
        "toolbar/tab-drag.js",
        "toolbar/dock.js",
        "toolbar/tabs.js",
        "toolbar/window.js",
        "toolbar/buttons.js",
        "toolbar/address.js",
        "toolbar/bookmark-bar.js",
        "toolbar/panels.js",
        "toolbar/panels/passwords.js",
        "toolbar/panels/bookmarks.js",
        "toolbar/panels/history.js",
        "toolbar/panels/settings.js",
        "toolbar/panels/clear-data.js",
        "toolbar/panels/import.js",
        "toolbar/shortcuts.js",
        "toolbar/api.js",
    ],
};

/// Burbuja sobre la página: una vista por modo (`pop.show({ mode })`).
pub(crate) const POPUP_HTML: &str = page! {
    css: [
        "shared/theme.css",
        "popup/css/base.css",
        "popup/css/suggest.css",
        "popup/css/menu.css",
        "popup/css/find.css",
        "popup/css/downloads.css",
        "popup/css/bookmarks.css",
    ],
    body: "popup/body.html",
    js: [
        "shared/dom.js",
        "shared/accent.js",
        "shared/sites.js",
        "popup/base.js",
        "popup/size.js",
        "popup/views/suggest.js",
        "popup/views/fill.js",
        "popup/views/locked.js",
        "popup/views/unlock.js",
        "popup/views/save.js",
        "popup/views/find.js",
        "popup/views/download.js",
        "popup/views/bookmark.js",
        "popup/views/folder.js",
        "popup/views/folder-name.js",
        "popup/views/downloads.js",
        "popup/views/menu.js",
        "popup/views/info.js",
        "popup/api.js",
    ],
};

/// Lo que muestra una pestaña nueva: el logo. Va aparte de CONTENT_JS para no cargarlo en cada página.
pub(crate) fn start_js() -> &'static str {
    use base64::{engine::general_purpose::STANDARD, Engine};
    static JS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        START_JS.replace("%LOGO%", &STANDARD.encode(include_bytes!("../assets/logo-inicio.webp")))
    });
    &JS
}

pub(crate) const START_JS: &str = js!["start/logo.js"];

/// Script inyectado en cada página (solo actúa en el frame principal): formularios de login, buscar,
/// enlaces en segundo plano, llamadas… No guarda nada en cookies, localStorage ni sessionStorage.
pub(crate) const CONTENT_JS: &str = js![
    "content/once.js",
    "content/base.js",
    "content/login-capture.js",
    "content/links.js",
    "content/find.js",
    "content/navigation.js",
    "content/position.js",
    "content/calls.js",
    "content/page-events.js",
    "content/login-fill.js",
];
