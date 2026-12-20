//! Eventos internos y mensajes JSON de la barra (`ui`) y de las páginas (`page`).

mod page;
mod ui;

pub(crate) use page::{FieldRect, LoginStep, PageMsg};
pub(crate) use ui::{ClearData, Edge, UiMsg};

use crate::downloads::DlEvent;
use crate::keys;
use serde::{Deserialize, Deserializer};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tao::window::WindowId;
use zeroize::Zeroizing;

pub(crate) enum UserEvent {
    /// Mensaje de la barra o la burbuja de una ventana.
    Ui { win: WindowId, body: String },
    Content { tab: u64, src: String, body: String },
    /// Atajo de teclado con el foco en una página, o en la barra o burbuja de una ventana.
    Key { tab: u64, key: keys::Key },
    WinKey { win: WindowId, key: keys::Key },
    PageLoad { tab: u64, url: String, finished: bool },
    Title { tab: u64, title: String },
    /// Una página pide abrir un enlace en pestaña nueva (target=_blank, window.open).
    OpenTab { tab: u64, url: String },
    Dl(u64, DlEvent),
    Favicon { tab: u64, url: String, png: Vec<u8> },
    /// Íconos leídos de otros navegadores en segundo plano: encontrados y hosts buscados.
    ImportedIcons { found: HashMap<String, Vec<u8>>, tried: HashSet<String> },
    /// Fin de ClearBrowsingData del perfil de WebView2.
    Cleared(Result<(), String>),
    /// Cambió el zoom de una pestaña (Ctrl+rueda, Ctrl+±, o lo fijó el navegador).
    Zoom { tab: u64, factor: f64 },
    /// Un video (u otro elemento) entró o salió de pantalla completa (requestFullscreen).
    FullScreen { tab: u64, on: bool },
    /// URLs que llegan de otra ejecución de Duckint (p. ej. enlace abierto desde otra aplicación).
    External(Vec<String>),
    /// Quedó instalada una versión nueva de Duckint (corre desde el próximo inicio): texto del aviso.
    Updated(String),
    /// Terminó la descarga de las listas de bloqueo.
    AdblockLists(Result<(), String>),
    /// Motor de bloqueo armado en otro hilo (serializado).
    AdblockEngine(Result<Vec<u8>, String>),
    /// Navegación cancelada porque la URL traía parámetros de rastreo: se carga limpia.
    CleanNav { tab: u64, url: String },
    /// Empezó una navegación de la página principal: se muestra "cargando" antes de que responda el servidor.
    NavStart { tab: u64 },
    /// Crear la vista de reserva para la próxima pestaña nueva.
    MakeSpare,
    /// Plazo máximo para mostrar una pestaña que se está recargando.
    Reveal(u64),
    /// Devolver el foco a la barra de direcciones de una pestaña nueva (WebView2 lo toma al mostrarse).
    FocusAddress(u64),
    /// La ventana volvió al frente: devolver el foco a la página o a la barra.
    Refocus(WindowId),
    /// El foco entró a la barra de una ventana o a una página (para saber a cuál devolverlo).
    BarFocus(WindowId),
    PageFocus(u64),
    /// Latido del trace: si llega atrasado, el hilo de la interfaz estuvo trabado.
    Ping(Instant),
    /// Revisar el estado real de las descargas vivas (respaldo de los eventos de WebView2).
    DlPoll,
}

/// Texto que se borra de la memoria al soltarlo.
fn secret<'de, D: Deserializer<'de>>(d: D) -> Result<Zeroizing<String>, D::Error> {
    String::deserialize(d).map(Zeroizing::new)
}

pub(crate) fn js_str(s: &str) -> Zeroizing<String> {
    Zeroizing::new(serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nombres de los mensajes que aparecen en un archivo de la interfaz (`{ t: 'nombre'`).
    fn sent(src: &str) -> Vec<&str> {
        src.split("{ t: '").skip(1).filter_map(|r| r.split('\'').next()).collect()
    }

    /// El nombre existe en el tipo, aunque aquí falten los datos del mensaje.
    fn known<T: serde::de::DeserializeOwned>(name: &str) -> bool {
        match serde_json::from_value::<T>(serde_json::json!({ "t": name })) {
            Ok(_) => true,
            Err(e) => !e.to_string().contains("unknown variant"),
        }
    }

    #[test]
    fn todo_lo_que_manda_la_interfaz_existe() {
        for src in [crate::ui::TOOLBAR_HTML, crate::ui::POPUP_HTML] {
            let names = sent(src);
            assert!(names.len() > 20, "no se encontraron los mensajes");
            for n in names {
                assert!(known::<UiMsg>(n), "mensaje desconocido: {n}");
            }
        }
        assert!(!known::<UiMsg>("no-existe"));
    }

    /// Un componente que no está en las listas de `ui.rs` no se carga, y nada más lo avisaría.
    #[test]
    fn todos_los_componentes_se_usan() {
        fn check(dir: &std::path::Path) {
            for f in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                if f.is_dir() {
                    check(&f);
                    continue;
                }
                let part = std::fs::read_to_string(&f).unwrap();
                let used = [crate::ui::TOOLBAR_HTML, crate::ui::POPUP_HTML, crate::ui::CONTENT_JS, crate::ui::START_JS].iter().any(|p| p.contains(&part));
                assert!(used, "falta en ui.rs: {}", f.display());
            }
        }
        check(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui"));
    }

    #[test]
    fn todo_lo_que_manda_la_pagina_existe() {
        let names = sent(crate::ui::CONTENT_JS);
        assert!(names.len() > 8, "no se encontraron los mensajes");
        for n in names {
            assert!(known::<PageMsg>(n), "mensaje desconocido: {n}");
        }
    }
}
