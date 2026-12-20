//! El navegador: estado (`App`, `Win`, `Tab`) y un archivo por cada parte que lo maneja.
//! Los submódulos ven todo lo de aquí con `use super::*`.

mod bar;
mod bookmarks;
mod docking;
mod download_list;
mod events;
mod filters;
mod find;
mod importing;
mod passwords;
mod popup;
mod run;
mod session;
mod settings;
mod tabs;
mod theme;
mod window;
mod zoom;

pub(crate) use run::run;
use window::{build_win, logical_size, rect, win_bounds};
use theme::{tao_theme, theme_bg, wry_theme};

use crate::messages::{js_str, ClearData, Edge, FieldRect, LoginStep, PageMsg, UiMsg, UserEvent};
use crate::platform::*;
use crate::ui::{CONTENT_JS, POPUP_HTML, TOOLBAR_HTML};
use crate::urls::*;
use crate::webview::*;
use crate::{adblock, defaults, downloads, favicons, guard, history, import, instance, keys, privacy, store, trace, update};
use crate::downloads::{DlEvent, Download};
use crate::history::History;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use crate::store::{Bookmark, Session, SessionTab, Settings};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Window, WindowBuilder, WindowId};
use crate::vault::Vault;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{
    MemoryUsageLevel, NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView,
    WebViewBuilderExtWindows, WebViewExtWindows,
};
use zeroize::Zeroizing;

const TOOLBAR_H: f64 = 102.0;
/// Espera máxima con la página anterior a la vista mientras se recarga una pestaña.
const REVEAL_TIMEOUT: Duration = Duration::from_millis(2500);
const POPUP_Y: f64 = 74.0;
const POPUP_W: f64 = 360.0;
/// Distancia entre la burbuja de contraseñas y el campo de login (queda a su izquierda).
const FIELD_GAP: f64 = 80.0;
const HOUSEKEEPING_EVERY: Duration = Duration::from_secs(30);
/// Con menos RAM libre que esto en Windows, las pestañas de fondo se suspenden tras 5 minutos.
const LOW_MEMORY_MB: u64 = 800;
const LOW_MEMORY_SUSPEND: Duration = Duration::from_secs(5 * 60);
/// La pestaña de reserva (Ctrl+T instantáneo) solo se mantiene con al menos esta RAM libre en el PC.
const SPARE_MIN_FREE_MB: u64 = 2048;
const NEW_TAB: &str = "about:blank";
/// Pestañas de fondo que puede pedir una página: ráfaga y reposición por segundo.
const BG_BURST: f64 = 15.0;
const BG_PER_SEC: f64 = 1.0;

#[derive(Clone, Copy, PartialEq)]
enum PopKind {
    Suggest,
    Fill,
    Save,
    Download,
    Menu,
    Find,
    Downloads,
    /// Burbujas ancladas a la barra de marcadores: editar marcador, carpeta abierta, nombre de carpeta.
    Bar,
}

/// Ancho de la burbuja de descargas.
const DL_POPUP_W: f64 = 380.0;
/// Ancho de las burbujas de la barra de marcadores.
const BM_POPUP_W: f64 = 320.0;

struct Tab {
    id: u64,
    url: String,
    title: String,
    pinned: bool,
    loading: bool,
    view: Option<WebView>,
    last_active: Instant,
    /// Estado guardado al pasar a segundo plano, para volver al mismo punto tras suspenderla.
    scroll_y: f64,
    media_t: f64,
    restore: bool,
    /// Zoom actual de la vista.
    zoom: f64,
    /// En llamada (cámara/micrófono o WebRTC activos, según content.js): no se suspende.
    in_call: bool,
}

impl Tab {
    /// URL actual: la de la vista viva (incluye cambios por pushState de apps como YouTube) o la guardada.
    fn live_url(&self) -> String {
        self.view
            .as_ref()
            .and_then(|v| v.url().ok())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| self.url.clone())
    }

    fn new(id: u64, url: &str, title: &str, pinned: bool) -> Self {
        Self {
            id,
            url: url.to_string(),
            title: title.to_string(),
            pinned,
            loading: false,
            view: None,
            last_active: Instant::now(),
            scroll_y: 0.0,
            media_t: 0.0,
            restore: false,
            zoom: 1.0,
            in_call: false,
        }
    }
}

/// Lo que se recuerda de una pestaña cerrada para reabrirla.
struct ClosedTab {
    url: String,
    title: String,
    pinned: bool,
    index: usize,
}

/// Cuántas pestañas cerradas se recuerdan.
const MAX_CLOSED: usize = 25;

#[derive(Clone, Copy)]
struct Reveal {
    /// Pestaña activa cuya vista se está recargando (todavía oculta).
    tab: u64,
    /// Pestaña cuya página sigue a la vista mientras tanto.
    old: Option<u64>,
}

struct Pending {
    tab: u64,
    origin: String,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

struct Paths {
    bookmarks: std::path::PathBuf,
    folders: std::path::PathBuf,
    session: std::path::PathBuf,
    downloads: std::path::PathBuf,
    settings: std::path::PathBuf,
    nosave: std::path::PathBuf,
    zoom: std::path::PathBuf,
    /// Última carpeta donde se guardó una descarga.
    dl_dir: std::path::PathBuf,
    /// Carpeta local de esta ventana (perfil de WebView2, instancia); en la privada, la temporal.
    local: std::path::PathBuf,
    /// Carpeta local del perfil normal (listas de bloqueo compartidas con la ventana privada).
    local_main: std::path::PathBuf,
}

struct Popup {
    /// Campo de login de la página (x, y, ancho, alto en la vista): la burbuja de rellenar va pegada a él.
    field: Option<(f64, f64, f64, f64)>,
    /// Centrada en la ventana (cuando pide la contraseña maestra).
    center: bool,
    kind: Option<PopKind>,
    x: f64,
    w: f64,
    h: f64,
    focus: bool,
}

/// Una ventana del navegador: su barra, su burbuja y sus pestañas.
/// Orden de campos = orden de destrucción: primero las vistas web, al final la ventana.
struct Win {
    tabs: Vec<Tab>,
    popup_view: WebView,
    toolbar: WebView,
    active: usize,
    panel: bool,
    popup: Popup,
    /// Carpeta mostrada en la burbuja de la barra (para que otro clic la cierre).
    open_folder: Option<String>,
    /// Pestaña con un elemento en pantalla completa: la ventana ocupa el monitor y la barra se oculta.
    fullscreen: Option<u64>,
    /// Pestaña recargándose oculta mientras se sostiene la página anterior en pantalla.
    reveal: Option<Reveal>,
    /// El último foco fue de la barra (no de una página).
    bar_focus: bool,
    maximized: bool,
    window: Window,
}

/// Arrastre de una pestaña fuera de la barra: se hace al terminar el evento, cuando hay acceso al
/// bucle de eventos para crear la ventana nueva.
struct Tear {
    tab: u64,
    /// Punto de la pantalla donde se soltó (píxeles físicos).
    x: i32,
    y: i32,
}

// Orden de campos = orden de destrucción: primero las ventanas (y sus vistas), después el perfil.
struct App {
    /// Ventana sobre la que se trabaja: la enfocada, o la del evento que se está atendiendo.
    w: Win,
    /// El resto de las ventanas (sin orden).
    others: Vec<Win>,
    /// Última ventana enfocada por el usuario: recibe los enlaces externos y los avisos globales.
    focused: WindowId,
    tear: Option<Tear>,
    /// Ventana que está mostrando dónde entraría la pestaña que se arrastra.
    dock_hint: Option<WindowId>,
    ctx: WebContext,
    next_id: u64,
    next_tick: Instant,
    pending: Option<Pending>,
    /// Sitios donde se cerró la burbuja de guardar en esta sesión (no se vuelve a ofrecer hasta reiniciar).
    dismissed: HashSet<String>,
    /// Sitios donde nunca se ofrece guardar la contraseña (persistente, nosave.json).
    never_save: Vec<String>,
    /// Zoom elegido por sitio (host → factor), zoom.json.
    zooms: HashMap<String, f64>,
    /// Última búsqueda en la página (Ctrl+F la repite).
    find_q: String,
    /// Pestañas de fondo abiertas seguidas desde una misma pestaña: (pestaña de origen, cuántas).
    bg_run: Option<(u64, usize)>,
    /// Ventana privada: perfil temporal InPrivate, sin historial ni sesión.
    private: bool,
    opts: ViewOpts,
    /// Motor de bloqueo de anuncios (None mientras se arma o si está apagado).
    adblock: adblock::Shared,
    adblock_hooked: HashSet<u64>,
    /// Vista en blanco creada de antemano para que la próxima pestaña nueva aparezca al instante.
    spare: Option<(u64, WebView)>,
    /// Pestañas cerradas, la última al final (Ctrl+Shift+T las reabre). Solo en memoria.
    closed: Vec<ClosedTab>,
    /// Anti-rastreo (prevención estricta, GPC y limpieza de URLs); lo leen los handlers de cada pestaña.
    antitrack: privacy::Flag,
    /// Último relleno (pestaña, origen, usuario): en logins de dos pasos la contraseña se completa sola.
    last_fill: Option<(u64, String, String)>,
    /// Último campo de login informado por cada pestaña.
    fields: HashMap<u64, (f64, f64, f64, f64)>,
    bookmarks: Vec<Bookmark>,
    /// Carpetas de marcadores, en orden. Un marcador con `folder` vacío va suelto en la barra.
    folders: Vec<String>,
    history: History,
    favicons: favicons::Favicons,
    downloads: Vec<Download>,
    dl_tab: HashMap<u64, u64>,
    dl_hook: downloads::Hook,
    dl_ui_at: Instant,
    settings: Settings,
    vault: Vault,
    paths: Paths,
    proxy: EventLoopProxy<UserEvent>,
    /// Tope de pestañas de fondo pedidas por las páginas.
    bg_limit: guard::Bucket,
    quit: bool,
}
