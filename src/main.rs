// Navegador liviano sobre WebView2.
// - Un solo motor (perfil compartido) para todas las pestañas.
// - Pestañas inactivas: ocultas + memoria "baja"; tras N minutos se destruye su vista (libera el renderer).
// - Bóveda de contraseñas propia (vault.rs) con burbuja de login, historial (history.rs),
//   descargas propias (downloads.rs), marcadores/sesión/configuración (store.rs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock;
mod app;
mod defaults;
mod downloads;
mod favicons;
mod guard;
mod history;
mod import;
mod instance;
mod keys;
mod messages;
mod platform;
mod privacy;
mod store;
mod trace;
mod ui;
mod update;
mod urls;
mod vault;
mod webview;

fn main() {
    app::run();
}
