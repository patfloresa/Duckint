// Navegador liviano sobre WebView2.
// - Un solo motor (perfil compartido) para todas las pestañas.
// - Pestañas inactivas: ocultas + memoria "baja"; tras N minutos se destruye su vista (libera el renderer).
// - Bóveda de contraseñas propia (vault.rs) con burbuja de login, historial (history.rs),
//   descargas propias (downloads.rs), marcadores/sesión/configuración (store.rs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock;
mod privacy;
mod defaults;
mod downloads;
mod favicons;
mod guard;
mod history;
mod import;
mod instance;
mod store;
mod update;
mod vault;

use downloads::{DlEvent, Download};
use history::History;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use store::{Bookmark, Session, SessionTab, Settings};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Window, WindowBuilder, WindowId};
use vault::Vault;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{
    MemoryUsageLevel, NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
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
const TOOLBAR_HTML: &str = include_str!("toolbar.html");
const POPUP_HTML: &str = include_str!("popup.html");
const CONTENT_JS: &str = include_str!("content.js");

enum UserEvent {
    /// Mensaje de la barra o la burbuja de una ventana.
    Ui { win: WindowId, body: String },
    Content { tab: u64, src: String, body: String },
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
    /// Latido del trace: si llega atrasado, el hilo de la interfaz estuvo trabado.
    Ping(Instant),
    /// Revisar el estado real de las descargas vivas (respaldo de los eventos de WebView2).
    DlPoll,
}

pub mod trace {
    use std::io::Write;
    use std::sync::atomic::AtomicU64;
    pub static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    /// Peticiones revisadas por el bloqueador y cuántas bloqueó (para la foto de estado).
    pub static CHECKED: AtomicU64 = AtomicU64::new(0);
    pub static TICKS: AtomicU64 = AtomicU64::new(0);
    pub static BLOCKED: AtomicU64 = AtomicU64::new(0);
    /// Se activa con la variable DUCKINT_TRACE (ruta del archivo) o creando `trace.on` en la
    /// carpeta local (%LOCALAPPDATA%\Navegador): así queda activo también desde el acceso directo.
    static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    const MAX_BYTES: u64 = 20 * 1024 * 1024;

    fn open() -> Option<std::sync::Mutex<std::fs::File>> {
        let local = std::env::var_os("NAVEGADOR_HOME")
            .map(|h| std::path::PathBuf::from(h).join("local"))
            .or_else(|| dirs::data_local_dir().map(|d| d.join("Navegador")))?;
        let path = match std::env::var_os("DUCKINT_TRACE") {
            Some(p) => std::path::PathBuf::from(p),
            None if local.join("trace.on").exists() => local.join("trace.txt"),
            None => return None,
        };
        // Un archivo por uso diario: al pasar de 20 MB el anterior queda como trace-viejo.txt.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = std::fs::rename(&path, path.with_file_name("trace-viejo.txt"));
        }
        let f = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
        Some(std::sync::Mutex::new(f))
    }

    pub fn enabled() -> bool {
        FILE.get_or_init(open).is_some()
    }

    pub fn log(msg: &str) {
        let Some(m) = FILE.get_or_init(open) else { return };
        let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
        let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        if let Ok(mut f) = m.lock() {
            let _ = writeln!(
                f,
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{t:9.3}s] {msg}",
                now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
            );
        }
    }

    /// Solo el tipo de un mensaje JSON ("t"): nunca su contenido (puede traer contraseñas).
    pub fn kind_of(body: &str) -> &str {
        body.split("\"t\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("?")
    }
}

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

/// Niveles de zoom de Ctrl+± (los de Chrome).
const ZOOM_STEPS: &[f64] = &[0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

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
    /// Último atajo recibido de una página (freno contra abrir pestañas en bucle).
    last_key: Instant,
    quit: bool,
}

fn main() {
    trace::log("proceso iniciado");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let private = args.iter().any(|a| a == "--private");
    let open_urls: Vec<String> = args.iter().filter_map(|a| defaults::arg_to_url(a)).collect();

    // NAVEGADOR_HOME: perfil aparte (pruebas o un segundo perfil) sin tocar los datos normales.
    let home = std::env::var_os("NAVEGADOR_HOME").map(std::path::PathBuf::from);
    let local_main = match &home {
        Some(h) => h.join("local"),
        None => dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Navegador"),
    };
    let roaming = match &home {
        Some(h) => h.join("roaming"),
        None => dirs::config_dir().unwrap_or_else(|| local_main.clone()).join("Navegador"),
    };
    // Ventana privada: perfil de WebView2 y datos de navegación en una carpeta temporal que se borra
    // al salir. Marcadores, configuración y bóveda son los de siempre.
    let local = if private {
        cleanup_private_dirs();
        std::env::temp_dir().join(format!("{PRIVATE_PREFIX}{}", std::process::id()))
    } else {
        local_main.clone()
    };
    let browsing = if private { local.join("datos") } else { roaming.clone() };

    // Si ya hay un Duckint abierto, le pasa los enlaces y termina.
    if !private && instance::forward(&local, &open_urls) {
        return;
    }
    if !private {
        defaults::refresh_icon_if_changed(&local_main);
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    if !private {
        let p = proxy.clone();
        instance::listen(&local, move |urls| {
            let _ = p.send_event(UserEvent::External(urls));
        });
        let p = proxy.clone();
        update::start(move |msg| {
            let _ = p.send_event(UserEvent::Updated(msg));
        });
    }

    let paths = Paths {
        bookmarks: roaming.join("bookmarks.json"),
        folders: roaming.join("bookmark-folders.json"),
        session: browsing.join("session.json"),
        downloads: browsing.join("downloads.json"),
        settings: roaming.join("settings.json"),
        nosave: roaming.join("nosave.json"),
        zoom: browsing.join("zoom.json"),
        dl_dir: roaming.join("download-dir.json"),
        local: local.clone(),
        local_main: local_main.clone(),
    };
    let settings: Settings = store::load(&paths.settings);
    let opts = ViewOpts { private, gpu: settings.gpu };

    // Perfil de WebView2 (cookies = sesiones iniciadas, caché). Las contraseñas NO van aquí.
    let mut ctx = WebContext::new(Some(local.join("perfil")));
    let session: Session = if private { Session::default() } else { store::load(&paths.session) };
    let first_win = build_win(&event_loop, &mut ctx, &opts, &settings, &proxy, private, session.bounds, session.maximized);
    trace::log("barra y burbuja creadas (WebView2 entorno listo)");

    let mut dl_list: Vec<Download> = store::load(&paths.downloads);
    for d in dl_list.iter_mut().filter(|d| d.state == "progress" || d.state == "paused") {
        d.state = "failed".into(); // quedó a medias en una ejecución anterior
    }
    let first_dl = dl_list.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    let focused = first_win.window.id();
    let mut app = App {
        w: first_win,
        others: Vec::new(),
        focused,
        tear: None,
        ctx,
        next_id: 1,
        next_tick: Instant::now() + HOUSEKEEPING_EVERY,
        pending: None,
        dismissed: HashSet::new(),
        never_save: store::load(&paths.nosave),
        zooms: store::load(&paths.zoom),
        find_q: String::new(),
        bg_run: None,
        private,
        opts,
        adblock: Rc::new(RefCell::new(None)),
        adblock_hooked: HashSet::new(),
        spare: None,
        closed: Vec::new(),
        antitrack: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(settings.antitrack)),
        last_fill: None,
        fields: HashMap::new(),
        bookmarks: store::load(&paths.bookmarks),
        folders: store::load(&paths.folders),
        history: History::load(browsing.join("history.json")),
        favicons: favicons::Favicons::load(browsing.join("favicons.json")),
        downloads: dl_list,
        dl_tab: HashMap::new(),
        dl_hook: downloads::Hook {
            ops: Rc::new(RefCell::new(HashMap::new())),
            counter: Rc::new(Cell::new(first_dl)),
            dir: Rc::new(RefCell::new(
                Some(store::load::<String>(&paths.dl_dir)).filter(|d| std::path::Path::new(d).is_dir()).map(Into::into)
                    .unwrap_or_else(|| dirs::download_dir().unwrap_or_else(|| local.join("Descargas"))),
            )),
            asking: Rc::new(RefCell::new(HashMap::new())),
        },
        dl_ui_at: Instant::now(),
        settings,
        vault: Vault::new(roaming.join("vault.bin")),
        paths,
        proxy,
        last_key: Instant::now(),
        quit: false,
    };
    // Ventanas extra de la sesión anterior: se crean primero (quedan detrás) y cada una muestra su
    // pestaña activa; la primera ventana se arma al final y queda enfocada.
    for sw in session.windows.iter().filter(|sw| !sw.tabs.is_empty()) {
        let win = build_win(&event_loop, &mut app.ctx, &app.opts, &app.settings, &app.proxy, private, sw.bounds, sw.maximized);
        let prev = std::mem::replace(&mut app.w, win);
        for st in &sw.tabs {
            let id = app.alloc_id();
            app.w.tabs.push(Tab::new(id, &st.url, &st.title, st.pinned));
        }
        let a = sw.active.min(app.w.tabs.len() - 1);
        app.w.active = a;
        app.apply_theme();
        app.activate(a);
        let extra = std::mem::replace(&mut app.w, prev);
        app.others.push(extra);
    }
    for st in &session.tabs {
        let id = app.alloc_id();
        app.w.tabs.push(Tab::new(id, &st.url, &st.title, st.pinned));
    }
    let mut first = session.active;
    for url in &open_urls {
        let id = app.alloc_id();
        app.w.tabs.push(Tab::new(id, url, "", false));
        first = app.w.tabs.len() - 1; // se muestra el enlace con el que se abrió
    }
    if app.w.tabs.is_empty() {
        let id = app.alloc_id();
        app.w.tabs.push(Tab::new(id, NEW_TAB, "", false));
    }
    if app.settings.adblock {
        app.start_adblock();
    }
    // Solo se crea la vista de la pestaña activa; el resto queda suspendida hasta abrirla.
    app.apply_theme(); // fondo oscuro/claro de la ventana desde el arranque
    // Marcadores y pestañas sin ícono: se buscan en los otros navegadores en un hilo aparte (no frena el arranque).
    let missing: HashSet<String> = app
        .bookmarks
        .iter()
        .map(|b| b.url.as_str())
        .chain(app.all_tabs().map(|t| t.url.as_str()))
        .filter(|u| !app.favicons.has(u))
        .filter_map(favicons::key)
        .collect();
    if !missing.is_empty() && !private {
        let p = app.proxy.clone();
        std::thread::spawn(move || {
            let mut found = HashMap::new();
            for s in import::installed() {
                let left: HashSet<String> = missing.iter().filter(|h| !found.contains_key(*h)).cloned().collect();
                if left.is_empty() { break }
                found.extend(import::Browser::locate(s.id).and_then(|b| b.favicons(&left)).unwrap_or_default());
            }
            let _ = p.send_event(UserEvent::ImportedIcons { found, tried: missing });
        });
    }
    let first = first.min(app.w.tabs.len() - 1);
    app.w.active = first;
    app.activate(first);
    app.w.window.set_focus();
    app.schedule_spare(Duration::from_secs(3)); // tras el arranque, sin frenar la primera página
    {
        let p = app.proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            if p.send_event(UserEvent::DlPoll).is_err() { break }
        });
    }

    trace::log(&format!(
        "arranque: primera vista creada. {} pestañas en sesión; bloqueador={} anti-rastreo={} gpu={} suspender a los {} min; RAM libre {} MB",
        app.all_tabs().count(),
        app.settings.adblock,
        app.settings.antitrack,
        app.settings.gpu,
        app.settings.suspend_minutes,
        available_memory_mb().unwrap_or(0)
    ));
    if trace::enabled() {
        let p = app.proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(20));
            if p.send_event(UserEvent::Ping(Instant::now())).is_err() { break }
        });
    }
    event_loop.run(move |event, target, control_flow| {
        let mut exit = false;
        let ev_t = Instant::now();
        let ev_name = match &event {
            Event::UserEvent(UserEvent::Ui { body, .. }) => format!("Ui {}", trace::kind_of(body)),
            Event::UserEvent(UserEvent::Content { .. }) => "Content".into(),
            Event::UserEvent(UserEvent::PageLoad { .. }) => "PageLoad".into(),
            Event::UserEvent(_) => "otro user".into(),
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => "housekeeping".into(),
            _ => "ventana".into(),
        };
        match event {
            Event::UserEvent(UserEvent::Ping(sent)) => {
                let lag = sent.elapsed();
                if lag > Duration::from_millis(60) {
                    trace::log(&format!("HILO UI TRABADO: ping atrasado {} ms", lag.as_millis()));
                }
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.housekeeping(),
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, .. } => {
                if app.select_win(window_id) {
                    app.layout();
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Focused(true), .. } => {
                if app.select_win(window_id) {
                    app.focused = window_id;
                    app.render(); // marcadores, bóveda o descargas pudieron cambiar desde otra ventana
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if app.select_win(window_id) {
                    app.close_win();
                }
            }
            Event::UserEvent(ev) => app.handle(ev),
            _ => {}
        }
        // Pestaña soltada fuera de la barra: se muda a una ventana nueva (hace falta el bucle para crearla).
        if let Some(t) = app.tear.take() {
            app.tear_off(target, t);
        }
        if app.quit {
            app.save_session();
            app.history.flush();
            app.favicons.flush();
            app.save_downloads();
            app.vault.lock();
            if !app.private {
                instance::release(&app.paths.local);
            }
            // La carpeta temporal de la ventana privada se borra en el próximo arranque de una
            // ventana privada (ahora los procesos de WebView2 todavía la tienen abierta).
            exit = true;
        }
        let took = ev_t.elapsed();
        if took > Duration::from_millis(30) {
            trace::log(&format!("evento lento {} ms: {}", took.as_millis(), ev_name));
        }
        *control_flow = if exit { ControlFlow::Exit } else { ControlFlow::WaitUntil(app.next_tick) };
    });
}


/// Crea una ventana sin marco con su barra y su burbuja. `bounds`: posición y tamaño físicos (de la
/// sesión o de dónde se soltó una pestaña); sin ellos, el tamaño de siempre donde lo ponga Windows.
#[allow(clippy::too_many_arguments)]
fn build_win(
    target: &EventLoopWindowTarget<UserEvent>,
    ctx: &mut WebContext,
    opts: &ViewOpts,
    settings: &Settings,
    proxy: &EventLoopProxy<UserEvent>,
    private: bool,
    bounds: Option<(i32, i32, u32, u32)>,
    maximized: bool,
) -> Win {
    let mut b = WindowBuilder::new()
        .with_title(if private { "Duckint (privada)" } else { "Duckint" })
        .with_window_icon(tao::platform::windows::IconExtWindows::from_resource(1, None).ok())
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(560.0, 380.0))
        // Sin barra de título de Windows: la zona de pestañas hace de barra (arrastrar, doble clic, botones).
        .with_decorations(false)
        .with_undecorated_shadow(true)
        // Oculta hasta tener fondo y barra con el tema: sin destello blanco al abrir.
        .with_visible(false)
        .with_theme(tao_theme(&settings.theme));
    if let Some((x, y, w, h)) = bounds.filter(|b| b.2 >= 200 && b.3 >= 150 && on_some_monitor(target, b.0, b.1)) {
        b = b
            .with_position(tao::dpi::PhysicalPosition::new(x, y))
            .with_inner_size(tao::dpi::PhysicalSize::new(w, h));
    }
    let window = b.build(target).expect("no se pudo crear la ventana");
    let bg = theme_bg(&settings.theme, &window);
    window.set_background_color(Some(bg));
    if maximized {
        window.set_maximized(true);
    }
    round_window(&window);
    let wid = window.id();
    let (w, _) = logical_size(&window);
    let p = proxy.clone();
    let toolbar = web_builder(ctx, opts)
        .with_html(TOOLBAR_HTML)
        // La barra y la burbuja solo muestran su propio HTML: tienen acceso total al IPC.
        .with_navigation_handler(|url| guard::chrome_nav_ok(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(rect(0.0, 0.0, w, TOOLBAR_H))
        .with_theme(wry_theme(&settings.theme))
        .with_background_color(bg)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            if guard::chrome_nav_ok(&req.uri().to_string()) {
                let _ = p.send_event(UserEvent::Ui { win: wid, body: req.into_body() });
            }
        })
        .build_as_child(&window)
        .expect("no se pudo crear la barra (¿está instalado WebView2?)");
    let p = proxy.clone();
    let popup_view = web_builder(ctx, opts)
        .with_html(POPUP_HTML)
        .with_navigation_handler(|url| guard::chrome_nav_ok(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(rect(0.0, POPUP_Y, POPUP_W, 120.0))
        .with_visible(false)
        .with_theme(wry_theme(&settings.theme))
        .with_background_color(bg)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            if guard::chrome_nav_ok(&req.uri().to_string()) {
                let _ = p.send_event(UserEvent::Ui { win: wid, body: req.into_body() });
            }
        })
        .build_as_child(&window)
        .expect("no se pudo crear la burbuja");
    window.set_visible(true);
    Win {
        tabs: Vec::new(),
        popup_view,
        toolbar,
        active: 0,
        panel: false,
        popup: Popup { field: None, center: false, kind: None, x: 0.0, w: POPUP_W, h: 120.0, focus: false },
        open_folder: None,
        fullscreen: None,
        reveal: None,
        maximized: false,
        window,
    }
}

/// ¿El punto (físico) cae en algún monitor? Una ventana guardada en un monitor que ya no está
/// conectado se deja donde la ponga Windows.
fn on_some_monitor(target: &EventLoopWindowTarget<UserEvent>, x: i32, y: i32) -> bool {
    target.available_monitors().any(|m| {
        let (p, s) = (m.position(), m.size());
        x + 40 >= p.x && x + 40 < p.x + s.width as i32 && y + 10 >= p.y && y + 10 < p.y + s.height as i32
    })
}

/// Posición y tamaño físicos de una ventana, para la sesión (sin maximizar: el tamaño normal no se
/// puede leer mientras está maximizada, así que se guarda lo que haya y la marca de maximizada).
fn win_bounds(w: &Window) -> Option<(i32, i32, u32, u32)> {
    if w.is_minimized() {
        return None;
    }
    let p = w.outer_position().ok()?;
    let s = w.inner_size();
    Some((p.x, p.y, s.width, s.height))
}

impl App {
    /// Deja como ventana de trabajo (`self.w`) la de este id. Falso si ya no existe.
    fn select_win(&mut self, id: WindowId) -> bool {
        if self.w.window.id() == id {
            return true;
        }
        let Some(i) = self.others.iter().position(|o| o.window.id() == id) else { return false };
        std::mem::swap(&mut self.w, &mut self.others[i]);
        true
    }

    /// Deja como ventana de trabajo la que tiene esta pestaña. Falso si la pestaña ya no existe.
    fn select_tab_win(&mut self, tab: u64) -> bool {
        if self.w.tabs.iter().any(|t| t.id == tab) {
            return true;
        }
        let Some(i) = self.others.iter().position(|o| o.tabs.iter().any(|t| t.id == tab)) else { return false };
        std::mem::swap(&mut self.w, &mut self.others[i]);
        true
    }

    /// Ventana que recibe lo que no es de ninguna en particular (enlaces externos, avisos).
    fn select_focused(&mut self) {
        let f = self.focused;
        if !self.select_win(f) {
            self.focused = self.w.window.id();
        }
    }

    /// Todas las pestañas de todas las ventanas.
    fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.w.tabs.iter().chain(self.others.iter().flat_map(|o| o.tabs.iter()))
    }

    /// Aplica `f` a cada ventana (cada una pasa por `self.w`); al final queda la que estaba.
    fn for_each_win(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        for i in 0..self.others.len() {
            std::mem::swap(&mut self.w, &mut self.others[i]);
            f(self);
            std::mem::swap(&mut self.w, &mut self.others[i]);
        }
    }

    /// Cierra la ventana de trabajo con sus pestañas. Si era la última, se sale.
    fn close_win(&mut self) {
        if self.others.is_empty() {
            self.quit = true;
            return;
        }
        let ids: Vec<u64> = self.w.tabs.iter().map(|t| t.id).collect();
        let next = self.others.pop().expect("hay otra ventana");
        let old = std::mem::replace(&mut self.w, next);
        trace::log(&format!("cerrar ventana con {} pestañas", old.tabs.len()));
        drop(old); // destruye sus vistas y luego la ventana
        for id in ids {
            self.forget_tab(id);
        }
        self.focused = self.w.window.id();
        self.w.window.set_focus();
        self.render();
        self.save_session();
    }

    /// Lo que se recuerda de una pestaña que ya no existe (cerrada o en una ventana cerrada).
    fn forget_tab(&mut self, id: u64) {
        self.adblock_hooked.remove(&id);
        self.fields.remove(&id);
        if self.pending.as_ref().is_some_and(|p| p.tab == id) {
            self.pending = None;
        }
    }

    /// Saca una pestaña de la ventana de trabajo sin destruir su vista. La ventana queda con otra
    /// pestaña activa (o sin pestañas: quien llama decide qué hacer con ella).
    fn detach_tab(&mut self, id: u64) -> Option<Tab> {
        let idx = self.tab_idx(id)?;
        let was_active = idx == self.w.active;
        if was_active && self.w.popup.kind.is_some() {
            self.hide_popup();
        }
        self.bg_run = None;
        // Una de las dos pestañas de una recarga en curso: se resuelve antes de quitarla.
        if let Some(r) = self.w.reveal {
            if r.old == Some(id) {
                self.reveal_now(r.tab);
            } else if r.tab == id {
                self.w.reveal = None;
                if let Some(v) = r.old.and_then(|o| self.tab_idx(o)).and_then(|i| self.w.tabs[i].view.as_ref()) {
                    let _ = v.set_visible(false);
                }
            }
        }
        if self.w.fullscreen == Some(id) {
            self.w.fullscreen = None;
            self.w.window.set_fullscreen(None);
            let _ = self.w.toolbar.set_visible(true);
        }
        let tab = self.w.tabs.remove(idx);
        if let Some(v) = &tab.view {
            let _ = v.set_visible(false);
        }
        if !self.w.tabs.is_empty() {
            if was_active {
                let n = idx.min(self.w.tabs.len() - 1);
                self.w.active = n;
                self.activate(n);
            } else {
                if idx < self.w.active {
                    self.w.active -= 1;
                }
                self.render();
            }
        }
        Some(tab)
    }

    /// Pestaña soltada fuera de la barra: se muda viva (sin recargar) a una ventana nueva donde se
    /// soltó. Si era la única de su ventana, se mueve la ventana entera.
    fn tear_off(&mut self, target: &EventLoopWindowTarget<UserEvent>, t: Tear) {
        if !self.select_tab_win(t.tab) {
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
        if let Some(v) = &tab.view {
            use tao::platform::windows::WindowExtWindows;
            if v.reparent(win.window.hwnd() as isize).is_err() {
                // Sin poder mudarla: se recarga en la ventana nueva desde su URL.
                tab.url = tab.live_url();
                tab.view = None;
                self.adblock_hooked.remove(&tab.id);
            }
        }
        let prev = std::mem::replace(&mut self.w, win);
        self.others.push(prev);
        self.w.tabs.push(tab);
        self.w.active = 0;
        self.focused = self.w.window.id();
        self.apply_theme_win();
        self.activate(0);
        self.layout();
        self.w.window.set_focus();
    }
}

impl App {
    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    fn tab_idx(&self, id: u64) -> Option<usize> {
        self.w.tabs.iter().position(|t| t.id == id)
    }

    fn active_id(&self) -> u64 {
        self.w.tabs.get(self.w.active).map(|t| t.id).unwrap_or(0)
    }

    fn active_view(&self) -> Option<&WebView> {
        self.w.tabs.get(self.w.active).and_then(|t| t.view.as_ref())
    }

    fn current_url(&self) -> String {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return String::new() };
        tab.view
            .as_ref()
            .and_then(|v| v.url().ok())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| tab.url.clone())
    }

    /// Zona de la página (x, y, ancho, alto en unidades lógicas).
    fn content_box(&self) -> (f64, f64, f64, f64) {
        let (w, h) = logical_size(&self.w.window);
        if self.w.fullscreen.is_some() {
            return (0.0, 0.0, w, h);
        }
        (0.0, TOOLBAR_H, w, (h - TOOLBAR_H).max(0.0))
    }

    fn content_rect(&self) -> Rect {
        let (x, y, w, h) = self.content_box();
        rect(x, y, w, h)
    }

    /// Ubica la vista de una pestaña en la zona de la página.
    fn place_page(&self, v: &WebView) {
        let _ = v.set_bounds(self.content_rect());
    }

    /// Pantalla completa pedida por la página (YouTube, reproductores…): ventana a todo el monitor,
    /// sin barra, y la página ocupando todo. Al salir (Esc o el botón del reproductor) vuelve como estaba.
    fn on_fullscreen(&mut self, tab: u64, on: bool) {
        let active = self.w.tabs.get(self.w.active).map(|t| t.id);
        if on {
            if active != Some(tab) {
                return;
            }
            self.hide_popup();
            self.w.fullscreen = Some(tab);
            self.w.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
        } else {
            if self.w.fullscreen != Some(tab) {
                return;
            }
            self.w.fullscreen = None;
            self.w.window.set_fullscreen(None);
        }
        let _ = self.w.toolbar.set_visible(self.w.fullscreen.is_none());
        self.layout();
        if let Some(v) = self.active_view() {
            raise(v);
            let _ = v.focus();
        }
    }

    fn layout(&mut self) {
        // Se cambió o cerró la pestaña que estaba en pantalla completa: se sale.
        if let Some(fs) = self.w.fullscreen {
            if self.w.tabs.get(self.w.active).map(|t| t.id) != Some(fs) {
                self.w.fullscreen = None;
                self.w.window.set_fullscreen(None);
                let _ = self.w.toolbar.set_visible(true);
            }
        }
        // Minimizada: la pestaña activa se oculta para que WebView2 deje de dibujar y animar
        // (Microsoft lo recomienda; minimizar no lo hace solo). Al restaurar llega otro Resized.
        if self.w.window.is_minimized() {
            if let Some(v) = self.active_view() {
                let _ = v.set_visible(false);
            }
            return;
        }
        let (w, h) = logical_size(&self.w.window);
        let max = self.w.window.is_maximized();
        if max != self.w.maximized {
            self.w.maximized = max;
            self.render(); // ícono de maximizar/restaurar
        }
        let _ = self.w.toolbar.set_bounds(rect(0.0, 0.0, w, if self.w.panel { h } else { TOOLBAR_H }));
        if let Some(v) = self.active_view() {
            self.place_page(v);
            if self.w.reveal.is_none() {
                let _ = v.set_visible(!self.w.panel);
            }
        }
        // La página que se sostiene mientras carga otra también sigue el tamaño de la ventana.
        if let Some(v) = self.w.reveal.and_then(|r| r.old).and_then(|o| self.tab_idx(o)).and_then(|i| self.w.tabs[i].view.as_ref()) {
            self.place_page(v);
        }
        // La de sugerencias y la de editar marcador siguen ancladas a su elemento; el resto, a la derecha.
        if matches!(self.w.popup.kind, Some(k) if k != PopKind::Suggest && k != PopKind::Bar) && !self.w.popup.center {
            self.w.popup.x = (w - self.w.popup.w - 8.0).max(0.0);
        }
        self.place_popup();
    }

    // ---------- burbuja (popup) ----------

    /// Muestra la burbuja: primero manda el contenido; se hace visible cuando informa su alto (pop-size).
    fn show_popup(&mut self, kind: PopKind, state: Value, focus: bool, anchor: Option<(f64, f64)>) {
        if self.w.panel {
            return;
        }
        if self.w.popup.kind == Some(PopKind::Find) && kind != PopKind::Find {
            self.find_clear();
        }
        let (w, _) = logical_size(&self.w.window);
        let (x, pw) = anchor.unwrap_or(((w - POPUP_W - 8.0).max(0.0), POPUP_W));
        self.w.popup.kind = Some(kind);
        self.w.popup.x = x;
        self.w.popup.w = pw;
        // Si pide la contraseña maestra: al centro y con el foco, lista para escribir.
        let asks_master = state["mode"] == "unlock" || (state["mode"] == "save" && state["vault"] != "unlocked");
        self.w.popup.center = asks_master;
        self.w.popup.field = None;
        self.w.popup.focus = focus || asks_master;
        self.popup_call(&format!("pop.show({state})"));
    }

    fn place_popup(&self) {
        if self.w.popup.kind.is_none() {
            return;
        }
        let (x, y) = if self.w.popup.center {
            let (w, h) = logical_size(&self.w.window);
            (((w - self.w.popup.w) / 2.0).max(0.0), ((h - self.w.popup.h) / 2.0).max(POPUP_Y))
        } else if let Some((fx, fy, _fw, _fh)) = self.w.popup.field.filter(|f| f.0 - FIELD_GAP - self.w.popup.w >= 8.0) {
            // A la izquierda del campo, separada FIELD_GAP: no tapa lo que se escribe ni el botón de
            // enviar. Alineada con el borde superior del campo, siempre dentro de la ventana.
            let (_, h) = logical_size(&self.w.window);
            let y = (TOOLBAR_H + fy).clamp(TOOLBAR_H, (h - self.w.popup.h - 8.0).max(TOOLBAR_H));
            (fx - FIELD_GAP - self.w.popup.w, y)
        } else {
            // Sin espacio a la izquierda: como burbuja del navegador, arriba a la derecha.
            // Editar marcador: justo bajo la barra de marcadores, debajo del marcador.
            (self.w.popup.x, if self.w.popup.kind == Some(PopKind::Bar) { TOOLBAR_H + 2.0 } else { POPUP_Y })
        };
        let _ = self.w.popup_view.set_bounds(rect(x, y, self.w.popup.w, self.w.popup.h));
        let s = self.w.window.scale_factor();
        round_view(&self.w.popup_view, self.w.popup.w * s, self.w.popup.h * s, 10.0 * s);
    }

    fn popup_sized(&mut self, h: f64) {
        if self.w.popup.kind.is_none() || self.w.panel {
            return;
        }
        self.w.popup.h = h.clamp(30.0, 560.0);
        self.place_popup();
        let _ = self.w.popup_view.set_visible(true);
        raise(&self.w.popup_view); // las pestañas nuevas quedan encima; la burbuja vuelve al frente
        if self.w.popup.focus {
            let _ = self.w.popup_view.focus();
            self.popup_call("pop.focusInput()"); // el foco nativo llega después del focus() de la página
        }
    }

    fn hide_popup(&mut self) {
        if let Some(kind) = self.w.popup.kind.take() {
            let _ = self.w.popup_view.set_visible(false);
            if kind == PopKind::Find {
                self.find_clear(); // quita los resaltados de la página
            }
        }
    }

    /// Burbuja bajo la barra de marcadores, alineada con el elemento en `x` y siempre dentro de la ventana.
    fn bar_popup(&mut self, state: Value, x: f64) {
        let (w, _) = logical_size(&self.w.window);
        let x = x.clamp(8.0, (w - BM_POPUP_W - 8.0).max(8.0));
        self.w.open_folder = None;
        self.show_popup(PopKind::Bar, state, true, Some((x, BM_POPUP_W)));
    }

    fn toggle_downloads(&mut self) {
        if self.w.popup.kind == Some(PopKind::Downloads) {
            self.hide_popup();
            return;
        }
        let (w, _) = logical_size(&self.w.window);
        let state = self.downloads_state();
        self.show_popup(PopKind::Downloads, state, false, Some(((w - DL_POPUP_W - 8.0).max(0.0), DL_POPUP_W)));
    }

    fn downloads_state(&self) -> Value {
        json!({
            "mode": "downloads",
            "downloads": self.downloads.iter().take(100).collect::<Vec<_>>(),
            "dlDir": self.dl_hook.dir.borrow().display().to_string(),
        })
    }

    fn popup_call(&self, js: &str) {
        let _ = self.w.popup_view.evaluate_script(&format!("window.pop && {js}"));
    }

    fn pop_result(&self, r: &Result<(), String>) {
        let payload = json!({ "ok": r.is_ok(), "error": r.as_ref().err() });
        self.popup_call(&format!("pop.result({payload})"));
    }

    /// 🔑 o página de login detectada: ofrece rellenar, o desbloquear/crear la bóveda.
    fn login_popup(&mut self, focus: bool) {
        let origin = origin_of(&self.current_url());
        let state = if !self.vault.exists() {
            json!({ "mode": "unlock", "create": true, "after": "fill", "origin": origin })
        } else if !self.vault.is_unlocked() {
            json!({ "mode": "unlock", "create": false, "after": "fill", "origin": origin })
        } else {
            json!({ "mode": "fill", "origin": origin, "creds": self.creds_for(&origin) })
        };
        let is_fill = state["mode"] == "fill";
        self.show_popup(PopKind::Fill, state, focus, None);
        if is_fill {
            self.w.popup.field = self.fields.get(&self.active_id()).copied();
        }
    }

    fn creds_for(&self, origin: &str) -> Vec<String> {
        if !self.vault.is_unlocked() {
            return Vec::new();
        }
        self.vault.find(origin).iter().map(|c| c.username.clone()).collect()
    }

    fn after_unlock(&mut self, after: &str) {
        match after {
            "passwords" => {
                self.hide_popup();
                self.ui_call("ui.openPanel('passwords')");
            }
            "fill" => {
                let creds = self.creds_for(&origin_of(&self.current_url()));
                if creds.len() == 1 {
                    self.fill(&creds[0]);
                    self.hide_popup();
                } else {
                    self.login_popup(false);
                }
            }
            _ => self.hide_popup(),
        }
    }

    // ---------- pestañas ----------

    fn build_view(&mut self, id: u64, url: &str) -> Option<WebView> {
        let bounds = self.content_rect();
        let bg = self.bg_color();
        let (p1, p2, p3, p4, p5) =
            (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let at = self.antitrack.clone();
        let antitrack = self.settings.antitrack;
        let bv_t = Instant::now();
        let mut b = web_builder(&mut self.ctx, &self.opts);
        if antitrack {
            b = b.with_initialization_script(privacy::GPC_JS);
        }
        let view = b
            .with_url(url)
            .with_bounds(bounds)
            .with_visible(false)
            .with_devtools(true)
            .with_hotkeys_zoom(true) // Ctrl+rueda, Ctrl+± y Ctrl+0
            .with_theme(wry_theme(&self.settings.theme))
            .with_background_color(bg)
            .with_initialization_script(CONTENT_JS)
            .with_navigation_handler(move |url| {
                trace::log(&format!("navegación pedida (NavigationStarting) id={id} {url}"));
                if url != NEW_TAB {
                    let _ = p5.send_event(UserEvent::NavStart { tab: id });
                }
                if !at.load(std::sync::atomic::Ordering::Relaxed) {
                    return true;
                }
                match privacy::clean_url(&url) {
                    Some(clean) => {
                        let _ = p5.send_event(UserEvent::CleanNav { tab: id, url: clean });
                        false
                    }
                    None => true,
                }
            })
            // Sin with_ipc_handler: wry define `window.ipc` como propiedad no configurable y rompe
            // páginas que declaran su propio `ipc` global (Google Sheets: "Problema al cargar").
            // Los mensajes llegan por chrome.webview.postMessage (ver hook_messages).
            .with_on_page_load_handler(move |ev, url| {
                let _ = p2.send_event(UserEvent::PageLoad { tab: id, url, finished: matches!(ev, PageLoadEvent::Finished) });
            })
            .with_document_title_changed_handler(move |title| {
                let _ = p3.send_event(UserEvent::Title { tab: id, title });
            })
            .with_new_window_req_handler(move |url, features| {
                // Ventanas con tamaño (popups de login OAuth) se permiten para no romper window.opener;
                // el resto (target=_blank) se abre como pestaña.
                if features.size.is_some() {
                    NewWindowResponse::Allow
                } else {
                    let _ = p4.send_event(UserEvent::OpenTab { tab: id, url });
                    NewWindowResponse::Deny
                }
            })
            .build_as_child(&self.w.window)
            .ok()?;
        downloads::hook(&view.webview(), &self.dl_hook, self.proxy.clone(), id, |tab, e| UserEvent::Dl(tab, e));
        favicons::hook(&view.webview(), self.proxy.clone(), id, |tab, url, png| UserEvent::Favicon { tab, url, png });
        hook_messages(&view.webview(), p1, id);
        guard::hook_external_schemes(&view.webview());
        guard::lock_settings(&view.webview());
        hook_zoom(&view, self.proxy.clone(), id);
        hook_fullscreen(&view.webview(), self.proxy.clone(), id);
        hook_process_failed(&view.webview(), id);
        privacy::hook_gpc(&view.webview(), self.antitrack.clone());
        privacy::set_level(&view.webview(), antitrack);
        if self.settings.adblock {
            adblock::hook(&view.webview(), self.adblock.clone()); // vista nueva: siempre sin filtro previo
            self.adblock_hooked.insert(id);
        }
        trace::log(&format!("build_view {} ms ({url})", bv_t.elapsed().as_millis()));
        Some(view)
    }

    /// Aplica el zoom guardado para el sitio de la pestaña (si cambió de sitio o se recreó la vista).
    /// Un cambio hecho por código no dispara ZoomFactorChanged: el estado se actualiza aquí.
    fn apply_site_zoom(&mut self, i: usize) {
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
    fn on_zoom(&mut self, tab: u64, factor: f64) {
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

    fn zoom_active(&mut self, dir: i64) {
        let Some(t) = self.w.tabs.get(self.w.active) else { return };
        let (id, z) = (t.id, zoom_step(t.zoom, dir));
        if t.view.as_ref().is_some_and(|v| v.zoom(z).is_ok()) {
            self.on_zoom(id, z);
        }
    }

    // ---------- buscar en la página ----------

    fn find_open(&mut self) {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return };
        if tab.view.is_none() || tab.url == NEW_TAB {
            return;
        }
        if self.w.popup.kind == Some(PopKind::Find) {
            self.popup_call("pop.focusInput()");
            let _ = self.w.popup_view.focus();
            return;
        }
        let state = json!({ "mode": "find", "q": self.find_q });
        self.show_popup(PopKind::Find, state, true, None);
    }

    fn find_clear(&self) {
        self.eval_active("window.__navFind && window.__navFind('', 0)");
    }

    // ---------- pestañas de fondo, enlaces externos ----------

    /// Clic medio / Ctrl+clic en un enlace: pestaña nueva detrás de la actual, cargando en segundo plano.
    fn open_background(&mut self, opener: u64, url: &str) {
        let n = match self.bg_run {
            Some((o, n)) if o == opener => n,
            _ => 0,
        };
        let pos = (self.w.active + 1 + n).min(self.w.tabs.len());
        let id = self.alloc_id();
        let mut tab = Tab::new(id, url, "", false);
        tab.loading = true;
        tab.view = self.build_view(id, url);
        if let Some(v) = &tab.view {
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Low);
        }
        self.w.tabs.insert(pos, tab); // pos > active: el índice activo no cambia
        self.apply_site_zoom(pos);
        self.bg_run = Some((opener, n + 1));
        if self.w.popup.kind.is_some() {
            raise(&self.w.popup_view);
        }
        self.render();
        self.save_session();
    }

    /// Enlaces que llegan de otra ejecución (Duckint como navegador predeterminado).
    fn on_external(&mut self, urls: Vec<String>) {
        if self.w.window.is_minimized() {
            self.w.window.set_minimized(false);
        }
        self.w.window.set_focus();
        // Llegan de otros programas: solo http(s), como las pestañas pedidas por páginas.
        for u in urls.into_iter().filter(|u| guard::web_url(u)) {
            self.new_tab(&u);
        }
    }

    /// Bloqueo de anuncios: arma el motor con las listas guardadas y las renueva si están viejas.
    fn start_adblock(&mut self) {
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

    fn build_adblock(&self) {
        let (local, p) = (self.paths.local_main.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let _ = p.send_event(UserEvent::AdblockEngine(adblock::build(&local)));
        });
    }

    fn hook_adblock(&mut self, i: usize) {
        let t = &self.w.tabs[i];
        if !self.settings.adblock || self.adblock_hooked.contains(&t.id) {
            return;
        }
        if let Some(v) = &t.view {
            adblock::hook(&v.webview(), self.adblock.clone());
            self.adblock_hooked.insert(t.id);
        }
    }

    fn record_visit(&mut self, url: &str, title: &str) {
        if !self.private {
            self.history.record(url, title);
        }
    }

    fn activate(&mut self, idx: usize) {
        if idx >= self.w.tabs.len() {
            return;
        }
        trace::log(&format!("ACTIVAR pestaña id={} suspendida={} {}", self.w.tabs[idx].id, self.w.tabs[idx].view.is_none(), self.w.tabs[idx].url));
        // La vista anterior se oculta DESPUÉS de mostrar la nueva: si no, por un instante
        // se ve el fondo de la ventana (destello).
        let prev = (idx != self.w.active).then_some(self.w.active);
        if prev.is_some() {
            self.bg_run = None;
            if self.w.popup.kind != Some(PopKind::Download) {
                self.hide_popup();
            }
        }
        let new_id = self.w.tabs[idx].id;
        let prev_id = prev.and_then(|p| self.w.tabs.get(p)).map(|t| t.id);
        // Lo que está en pantalla ahora: la página que se sostenía mientras cargaba otra, o la activa anterior.
        let pending = self.w.reveal.take();
        let on_screen = pending.and_then(|r| r.old).or(prev_id).filter(|&id| id != new_id);
        self.w.active = idx;
        let rebuilt = self.w.tabs[idx].view.is_none();
        if rebuilt {
            let url = self.w.tabs[idx].url.clone();
            let view = self.build_view(new_id, &url);
            self.w.tabs[idx].view = view;
            self.w.tabs[idx].zoom = 1.0;
            self.apply_site_zoom(idx);
        }
        if let Some(v) = &self.w.tabs[idx].view {
            self.place_page(v);
        }
        // Pestaña que se recarga (estaba destruida): la página anterior sigue a la vista hasta que la
        // nueva tenga contenido (reveal_now), en vez de mostrar una vista vacía mientras responde el servidor.
        let hold = rebuilt
            && !self.w.panel
            && on_screen.is_some_and(|id| self.tab_idx(id).is_some_and(|i| self.w.tabs[i].view.is_some()));
        let tab = &mut self.w.tabs[idx];
        tab.last_active = Instant::now();
        // Pestaña en blanco: el foco va a la barra de direcciones para escribir de inmediato.
        let blank = tab.url == NEW_TAB && tab.live_url() == NEW_TAB;
        if let Some(v) = &tab.view {
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Normal);
            if !hold {
                let _ = v.set_visible(!self.w.panel);
                if !self.w.panel && !blank {
                    let _ = v.focus();
                }
            }
        }
        if blank && !self.w.panel {
            self.focus_address();
        }
        for id in [prev_id, on_screen].into_iter().flatten() {
            if id == new_id || (hold && Some(id) == on_screen) {
                continue;
            }
            if let Some(old) = self.tab_idx(id).map(|i| &mut self.w.tabs[i]) {
                if Some(id) == prev_id {
                    old.last_active = Instant::now();
                }
                if let Some(v) = &old.view {
                    let _ = v.set_visible(false);
                    background_memory(v, old.in_call);
                }
            }
        }
        if hold {
            self.w.reveal = Some(Reveal { tab: new_id, old: on_screen });
            self.w.tabs[idx].loading = true;
            let p = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(REVEAL_TIMEOUT);
                let _ = p.send_event(UserEvent::Reveal(new_id));
            });
        }
        if self.w.popup.kind.is_some() {
            raise(&self.w.popup_view);
        }
        self.update_title();
        self.render();
        self.save_session();
    }

    /// La pestaña que se recargaba ya tiene contenido (o se acabó la espera): se muestra y se oculta
    /// la página que se había dejado a la vista.
    fn reveal_now(&mut self, tab: u64) {
        let Some(r) = self.w.reveal.filter(|r| r.tab == tab) else { return };
        self.w.reveal = None;
        trace::log(&format!("mostrar pestaña recargada id={tab}"));
        if self.active_id() == tab {
            if let Some(v) = self.active_view() {
                let _ = v.set_visible(!self.w.panel);
                if !self.w.panel {
                    let _ = v.focus();
                }
            }
        }
        if let Some(i) = r.old.filter(|&o| o != tab).and_then(|o| self.tab_idx(o)) {
            if let Some(v) = &self.w.tabs[i].view {
                let _ = v.set_visible(false);
                background_memory(v, self.w.tabs[i].in_call);
            }
        }
        if self.w.popup.kind.is_some() {
            raise(&self.w.popup_view);
        }
    }

    /// Pestaña nueva al final de la barra (Ctrl+T, +, marcadores, enlaces de otros programas).
    fn new_tab(&mut self, url: &str) {
        self.new_tab_at(url, self.w.tabs.len());
    }

    /// Enlace que abre una página (target=_blank, window.open): junto a la pestaña que lo abrió.
    fn new_tab_next(&mut self, url: &str) {
        self.new_tab_at(url, self.w.active + 1);
    }

    fn new_tab_at(&mut self, url: &str, pos: usize) {
        let pos = pos.min(self.w.tabs.len());
        // Pestaña nueva en blanco: se usa la vista que ya está creada de antemano (aparece al
        // instante, sin crear un WebView en ese momento) y se prepara otra en segundo plano.
        let tab = match self.spare.take().filter(|_| url == NEW_TAB) {
            Some((id, view)) => {
                // Se armó dentro de la ventana que estaba enfocada entonces: se trae a esta.
                use tao::platform::windows::WindowExtWindows;
                let _ = view.reparent(self.w.window.hwnd() as isize);
                let mut t = Tab::new(id, url, "", false);
                t.view = Some(view);
                t
            }
            None => Tab::new(self.alloc_id(), url, "", false),
        };
        self.w.tabs.insert(pos, tab); // pos > active: el índice activo no se desplaza
        self.activate(pos); // en blanco: activate ya deja el foco en la barra de direcciones
        if url == NEW_TAB {
            // La vista recién mostrada toma el foco un instante después: se reafirma.
            let (p, id) = (self.proxy.clone(), self.w.tabs[pos].id);
            std::thread::spawn(move || {
                for ms in [60, 250] {
                    std::thread::sleep(Duration::from_millis(ms));
                    let _ = p.send_event(UserEvent::FocusAddress(id));
                }
            });
            self.schedule_spare(Duration::from_millis(1200));
        }
    }

    /// Si la pestaña sigue activa y en blanco, el foco vuelve a la barra sin pisar lo tecleado.
    fn refocus_address(&mut self, tab: u64) {
        let Some(i) = self.tab_idx(tab) else { return };
        let t = &self.w.tabs[i];
        if i == self.w.active && !self.w.panel && t.url == NEW_TAB && t.live_url() == NEW_TAB {
            let _ = self.w.toolbar.focus();
            self.ui_call("ui.focusAddress(true)");
        }
    }

    /// Prepara (más tarde, para no competir con lo que se está mostrando) la vista de la próxima pestaña nueva.
    fn schedule_spare(&self, after: Duration) {
        if self.spare.is_some() {
            return;
        }
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(after);
            let _ = p.send_event(UserEvent::MakeSpare);
        });
    }

    fn make_spare(&mut self) {
        if self.spare.is_some() || self.quit {
            return;
        }
        if available_memory_mb().is_some_and(|mb| mb < SPARE_MIN_FREE_MB) {
            trace::log("poca RAM libre: sin pestaña de reserva");
            return;
        }
        let id = self.alloc_id();
        if let Some(view) = self.build_view(id, NEW_TAB) {
            let _ = view.set_memory_usage_level(MemoryUsageLevel::Low);
            self.spare = Some((id, view));
            // Crear un WebView2 le quita el foco a la ventana: si se estaba escribiendo en la barra
            // de una pestaña nueva, se le devuelve sin pisar lo tecleado.
            let active = self.active_id();
            self.refocus_address(active);
        }
    }

    fn close_tab(&mut self, id: u64) {
        let Some(idx) = self.tab_idx(id) else { return };
        // Cerrar la única pestaña de la única ventana cierra el navegador (como Ctrl+W en otros navegadores).
        if self.w.tabs.len() == 1 && self.others.is_empty() {
            self.quit = true;
            return;
        }
        let was_active = idx == self.w.active;
        if was_active && self.w.popup.kind == Some(PopKind::Find) {
            self.hide_popup();
        }
        self.bg_run = None;
        // Se cierra una de las dos pestañas de una recarga en curso: se resuelve antes de quitarla.
        if let Some(r) = self.w.reveal {
            if r.old == Some(id) {
                self.reveal_now(r.tab);
            } else if r.tab == id {
                self.w.reveal = None;
                if let Some(v) = r.old.and_then(|o| self.tab_idx(o)).and_then(|i| self.w.tabs[i].view.as_ref()) {
                    let _ = v.set_visible(false);
                }
            }
        }
        let t = &self.w.tabs[idx];
        let url = t.live_url();
        if url != NEW_TAB && !url.is_empty() {
            if self.closed.len() >= MAX_CLOSED {
                self.closed.remove(0);
            }
            self.closed.push(ClosedTab { url, title: t.title.clone(), pinned: t.pinned, index: idx });
        }
        self.w.tabs.remove(idx); // destruye su WebView y libera su memoria
        if self.pending.as_ref().is_some_and(|p| p.tab == id) {
            self.pending = None;
            if self.w.popup.kind == Some(PopKind::Save) {
                self.hide_popup();
            }
        }
        self.forget_tab(id);
        if self.w.tabs.is_empty() {
            // Última pestaña de una ventana entre varias: se cierra la ventana (como en Chrome).
            self.close_win();
            return;
        }
        if was_active {
            let n = idx.min(self.w.tabs.len() - 1);
            self.w.active = n;
            self.activate(n);
        } else {
            if idx < self.w.active {
                self.w.active -= 1;
            }
            self.render();
            self.save_session();
        }
    }

    /// Ctrl+Shift+T: reabre la última pestaña cerrada en su posición y la muestra.
    fn reopen_closed(&mut self) {
        let Some(c) = self.closed.pop() else { return };
        // Si solo queda la pestaña en blanco que apareció al cerrar la última, se reemplaza.
        let lone_blank = self.w.tabs.len() == 1 && self.w.tabs[0].url == NEW_TAB && self.w.tabs[0].live_url() == NEW_TAB;
        let id = self.alloc_id();
        let pos = c.index.min(self.w.tabs.len());
        if pos <= self.w.active && !self.w.tabs.is_empty() {
            self.w.active += 1; // la pestaña activa se desplaza una posición
        }
        self.w.tabs.insert(pos, Tab::new(id, &c.url, &c.title, c.pinned));
        if lone_blank {
            let blank = self.w.tabs[if pos == 0 { 1 } else { 0 }].id;
            self.close_tab(blank);
        }
        if let Some(i) = self.tab_idx(id) {
            self.activate(i);
        }
    }

    fn navigate(&mut self, input: &str) {
        let url = normalize(input, self.settings.search_template());
        if self.w.popup.kind == Some(PopKind::Suggest) {
            self.hide_popup();
        }
        let idx = self.w.active;
        self.w.tabs[idx].url = url.clone();
        match &self.w.tabs[idx].view {
            Some(v) => {
                let _ = v.load_url(&url);
                let _ = v.focus();
            }
            None => self.activate(idx),
        }
    }

    fn focus_address(&self) {
        let _ = self.w.toolbar.focus();
        self.ui_call("ui.focusAddress()");
    }

    fn eval_active(&self, js: &str) {
        if let Some(v) = self.active_view() {
            let _ = v.evaluate_script(js);
        }
    }

    // ---------- eventos ----------

    fn handle(&mut self, ev: UserEvent) {
        // Primero la ventana del evento: la de la barra que habló, la de la pestaña, o la enfocada.
        let found = match &ev {
            UserEvent::Ui { win, .. } => self.select_win(*win),
            UserEvent::Content { tab, .. }
            | UserEvent::PageLoad { tab, .. }
            | UserEvent::Title { tab, .. }
            | UserEvent::NavStart { tab }
            | UserEvent::CleanNav { tab, .. }
            | UserEvent::Zoom { tab, .. }
            | UserEvent::FullScreen { tab, .. }
            | UserEvent::Favicon { tab, .. }
            | UserEvent::Reveal(tab) => self.select_tab_win(*tab),
            // Una descarga o un enlace pueden seguir aunque se haya cerrado su pestaña.
            UserEvent::Dl(tab, _) | UserEvent::OpenTab { tab, .. } => {
                if !self.select_tab_win(*tab) {
                    self.select_focused();
                }
                true
            }
            _ => {
                self.select_focused();
                true
            }
        };
        if !found {
            return;
        }
        match ev {
            UserEvent::Ui { body, .. } => {
                let k = trace::kind_of(&body);
                // Teclas y sugerencias llegan por cada tecla: no aportan y llenarían el archivo.
                if !matches!(k, "suggest" | "pop-size" | "key-activity") {
                    trace::log(&format!("barra: acción '{k}'"));
                }
                self.on_ui(body)
            }
            UserEvent::Content { tab, src, body } => {
                let k = trace::kind_of(&body);
                if !matches!(k, "state" | "page-click" | "field") {
                    trace::log(&format!("página id={tab}: mensaje '{k}'"));
                }
                if k == "painted" {
                    self.reveal_now(tab); // la página recargada ya tiene contenido: se muestra
                    return;
                }
                self.on_content(tab, src, body)
            }
            UserEvent::PageLoad { tab, url, finished } => {
                trace::log(&format!("pagina {} id={tab} {url}", if finished { "TERMINÓ de cargar" } else { "empieza a cargar" }));
                if !finished {
                    self.fields.remove(&tab); // página nueva: el campo anterior ya no existe
                } else {
                    self.reveal_now(tab);
                }
                let Some(i) = self.tab_idx(tab) else { return };
                self.w.tabs[i].url = url.clone();
                self.apply_site_zoom(i); // zoom por sitio (Ctrl+± se recuerda para cada host)
                let t = &mut self.w.tabs[i];
                t.loading = !finished;
                if !finished {
                    t.in_call = false; // documento nuevo: la llamada anterior terminó
                }
                if finished && t.restore {
                    // Volvió de suspensión: mismo scroll y mismo minuto del video.
                    t.restore = false;
                    if let Some(v) = &t.view {
                        let _ = v.evaluate_script(&format!("window.__navRestore && window.__navRestore({}, {})", t.scroll_y, t.media_t));
                    }
                }
                if finished {
                    let title = t.title.clone();
                    self.record_visit(&url, &title);
                    self.save_session();
                } else if i == self.w.active && matches!(self.w.popup.kind, Some(PopKind::Fill | PopKind::Suggest | PopKind::Find)) {
                    self.hide_popup(); // la burbuja era para la página anterior
                }
                self.render();
            }
            UserEvent::Title { tab, title } => {
                let Some(i) = self.tab_idx(tab) else { return };
                self.w.tabs[i].title = title.clone();
                let url = self.w.tabs[i].url.clone();
                self.history.set_title(&url, &title);
                self.fix_bookmark_title(&url, &title);
                if i == self.w.active {
                    self.update_title();
                }
                self.render();
            }
            // Pedido por la página (target=_blank / window.open): solo http(s). Con load_url el host
            // se saltaría el bloqueo de Chromium a file:, y una página podría abrir archivos locales.
            UserEvent::MakeSpare => self.make_spare(),
            UserEvent::Reveal(tab) => self.reveal_now(tab),
            UserEvent::FocusAddress(tab) => self.refocus_address(tab),
            UserEvent::NavStart { tab } => {
                if let Some(i) = self.tab_idx(tab) {
                    if !self.w.tabs[i].loading {
                        self.w.tabs[i].loading = true;
                        self.render();
                    }
                }
            }
            UserEvent::CleanNav { tab, url } => {
                trace::log(&format!("navegación CANCELADA y relanzada sin parámetros de rastreo id={tab} {url}"));
                if let Some(v) = self.tab_idx(tab).and_then(|i| self.w.tabs[i].view.as_ref()) {
                    let _ = v.load_url(&url);
                }
            }
            UserEvent::OpenTab { url, .. } => {
                if guard::web_url(&url) {
                    self.new_tab_next(&url);
                }
            }
            UserEvent::Zoom { tab, factor } => self.on_zoom(tab, factor),
            UserEvent::FullScreen { tab, on } => self.on_fullscreen(tab, on),
            UserEvent::External(urls) => self.on_external(urls),
            UserEvent::Updated(text) => {
                if !self.w.panel && self.w.popup.kind.is_none() {
                    self.show_popup(PopKind::Download, json!({ "mode": "info", "text": text }), false, None);
                }
            }
            UserEvent::AdblockLists(r) => match r {
                Ok(()) => self.build_adblock(),
                Err(e) if self.adblock.borrow().is_none() => {
                    // Sin listas anteriores no hay bloqueo: se avisa. Con listas viejas se sigue con esas.
                    if !self.w.panel && self.w.popup.kind.is_none() {
                        self.show_popup(PopKind::Download, json!({ "mode": "info", "text": e, "error": true }), false, None);
                    }
                }
                Err(_) => {}
            },
            UserEvent::AdblockEngine(r) => {
                if self.settings.adblock {
                    *self.adblock.borrow_mut() = r.ok().and_then(|b| adblock::deserialize(&b));
                    trace::log("motor adblock listo");
                }
            }
            UserEvent::Dl(tab, e) => self.on_download(tab, e),
            UserEvent::DlPoll => self.poll_downloads(),
            UserEvent::ImportedIcons { found, tried } => {
                for h in &tried {
                    match found.get(h) {
                        Some(png) => {
                            self.favicons.set(&format!("https://{h}/"), png);
                        }
                        None => self.favicons.mark_missing(h),
                    }
                }
                self.favicons.flush();
                self.render();
            }
            UserEvent::Favicon { tab, url, png } => {
                // Solo si la pestaña sigue en ese sitio (pudo navegar mientras se leía el ícono).
                let same = self.tab_idx(tab).is_some_and(|i| favicons::key(&self.w.tabs[i].live_url()) == favicons::key(&url));
                if same && self.favicons.set(&url, &png) {
                    self.render();
                }
            }
            UserEvent::Cleared(r) => self.result("clear-data", r),
            UserEvent::Ping(_) => {}
        }
    }

    /// Si WebView2 no avisó un cambio (terminó, falló, avanzó), se aplica como si lo hubiera hecho.
    fn poll_downloads(&mut self) {
        for (id, state, received, total) in downloads::poll(&self.dl_hook.ops) {
            let Some(d) = self.downloads.iter().find(|d| d.id == id) else { continue };
            let tab = self.dl_tab.get(&id).copied().unwrap_or(0);
            if d.state != state {
                trace::log(&format!("descarga {id}: cambio de estado sin evento ({} -> {state})", d.state));
                self.on_download(tab, DlEvent::State { id, state, received });
            } else if d.received != received {
                self.on_download(tab, DlEvent::Progress { id, received, total });
            }
        }
    }

    fn on_download(&mut self, tab: u64, e: DlEvent) {
        match &e {
            DlEvent::Ask { id } => trace::log(&format!("descarga {id}: pide carpeta (pestaña id={tab})")),
            DlEvent::Started { id, path, total, .. } => trace::log(&format!("descarga {id}: empieza {path} ({total} bytes)")),
            DlEvent::State { id, state, received } => trace::log(&format!("descarga {id}: {state} ({received} bytes)")),
            DlEvent::Progress { .. } => {}
        }
        match e {
            DlEvent::Ask { id } => {
                // "Guardar como" en la última carpeta usada; cancelar el diálogo cancela la descarga.
                use tao::platform::windows::WindowExtWindows;
                let owner = windows::Win32::Foundation::HWND(self.w.window.hwnd() as _);
                let dir = downloads::resolve(&self.dl_hook, id, owner, self.proxy.clone(), tab, |tab, e| UserEvent::Dl(tab, e));
                if let Some(dir) = dir {
                    if !self.private {
                        store::save(&self.paths.dl_dir, &dir.display().to_string());
                    }
                }
            }
            DlEvent::Started { id, url, path, total } => {
                let name = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("descarga")
                    .to_string();
                self.dl_tab.insert(id, tab);
                self.downloads.insert(
                    0,
                    Download { id, url, path, name: name.clone(), received: 0, total, state: "progress".into(), started: history::now() },
                );
                if !matches!(self.w.popup.kind, Some(PopKind::Fill | PopKind::Save)) {
                    self.show_popup(PopKind::Download, json!({ "mode": "download", "name": name }), false, None);
                }
                self.render();
            }
            DlEvent::Progress { id, received, total } => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    d.received = received;
                    if total > 0 {
                        d.total = total;
                    }
                }
                if self.dl_ui_at.elapsed() >= Duration::from_millis(300) {
                    self.dl_ui_at = Instant::now();
                    self.render();
                }
            }
            DlEvent::State { id, state, received } => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    d.state = state.into();
                    d.received = received;
                    if state == "done" && d.total <= 0 {
                        d.total = received;
                    }
                }
                if matches!(state, "done" | "failed" | "canceled") {
                    self.dl_hook.ops.borrow_mut().remove(&id);
                    self.dl_tab.remove(&id);
                    self.save_downloads();
                }
                self.render();
            }
        }
    }

    fn on_content(&mut self, tab: u64, src: String, body: String) {
        let body = Zeroizing::new(body);
        // content.js comparte el mundo JS con la página: el mensaje puede venir de ella.
        if body.len() > guard::MAX_PAGE_MSG || !(guard::web_url(&src) || src == NEW_TAB) {
            return;
        }
        let Ok(mut v) = serde_json::from_str::<Value>(&body) else { return };
        let is_active = tab == self.active_id();
        let origin = origin_of(&src);
        if let Some(r) = v.get("r").filter(|r| r.is_object()) {
            let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
            if f("w") > 0.0 {
                self.fields.insert(tab, (f("x"), f("y"), f("w"), f("h")));
            }
        }
        match v["t"].as_str().unwrap_or("") {
            "field" => {
                // Clic en el usuario o la contraseña: con la bóveda bloqueada pide la clave maestra; desbloqueada,
                // ofrece rellenar si hay cuentas del sitio. Es un clic explícito, así que vale aunque se haya
                // cerrado la burbuja antes en este sitio.
                if v["click"].as_bool() != Some(true) || !is_active || !self.vault.exists() {
                    return;
                }
                if matches!(self.w.popup.kind, Some(PopKind::Fill)) {
                    self.w.popup.field = self.fields.get(&tab).copied();
                    self.place_popup();
                    return;
                }
                if self.w.popup.kind.is_some() {
                    return;
                }
                if !self.vault.is_unlocked() {
                    // Aviso chico bajo el campo y SIN foco: se puede seguir escribiendo. La clave
                    // maestra se pide solo al pulsar "Desbloquear". Con "Ahora no" no vuelve en el sitio.
                    if !self.dismissed.contains(&origin) {
                        let state = json!({ "mode": "locked", "origin": origin });
                        self.show_popup(PopKind::Fill, state, false, None);
                        self.w.popup.field = self.fields.get(&tab).copied();
                    }
                } else if !self.creds_for(&origin).is_empty() {
                    self.login_popup(false);
                }
            }
            "state" => {
                if let Some(i) = self.tab_idx(tab) {
                    self.w.tabs[i].scroll_y = v["y"].as_f64().unwrap_or(0.0).max(0.0);
                    self.w.tabs[i].media_t = v["media"].as_f64().unwrap_or(0.0).max(0.0);
                }
            }
            "in-call" => {
                if let Some(i) = self.tab_idx(tab) {
                    self.w.tabs[i].in_call = v["on"].as_bool() == Some(true);
                }
            }
            "url-changed" => {
                // Navegación interna (pushState): YouTube, Gmail, Jira… cambian de página sin recargar.
                let Some(i) = self.tab_idx(tab) else { return };
                if self.w.tabs[i].url != src && (src.starts_with("http://") || src.starts_with("https://")) {
                    let title = take_str(&mut v, "title");
                    self.w.tabs[i].url = src.clone();
                    self.record_visit(&src, &title);
                    self.save_session();
                    if is_active {
                        self.render();
                    }
                }
            }
            "page-click" => {
                if is_active && matches!(self.w.popup.kind, Some(PopKind::Suggest | PopKind::Menu | PopKind::Downloads | PopKind::Bar)) {
                    self.hide_popup();
                }
            }
            "login-form" => {
                // La burbuja ya no sale sola al cargar: aparece al hacer clic en un campo ("field").
                // Solo queda el segundo paso de un login en dos pasos: completa la contraseña de la cuenta elegida.
                if !is_active || !self.vault.is_unlocked() || v["step"].as_str() != Some("password") {
                    return;
                }
                if let Some((t, o, u)) = self.last_fill.clone() {
                    if t == tab && o == origin && self.vault.get(&o, &u).is_some() {
                        self.fill(&u);
                    }
                }
            }
            // Atajos: la página podría mandarlos sin tecla real; solo la pestaña activa y con freno.
            "key" if !is_active || self.last_key.elapsed() < Duration::from_millis(250) => {}
            "key" => {
                self.last_key = Instant::now();
                match v["k"].as_str().unwrap_or("") {
                    "t" => self.new_tab(NEW_TAB),
                    "w" => self.close_tab(tab),
                    "l" => self.focus_address(),
                    "h" => self.ui_call("ui.openPanel('history')"),
                    "j" => self.toggle_downloads(),
                    "f" => self.find_open(),
                    "n" => open_private_window(),
                    "reopen" => self.reopen_closed(),
                    _ => {}
                }
            }
            "open-bg" => {
                let url = take_str(&mut v, "url");
                if guard::web_url(&url) {
                    self.open_background(tab, &url);
                }
            }
            "find-result" => {
                if is_active && self.w.popup.kind == Some(PopKind::Find) {
                    let (i, n) = (v["i"].as_u64().unwrap_or(0), v["n"].as_u64().unwrap_or(0));
                    self.popup_call(&format!("pop.findCount({i}, {n})"));
                }
            }
            "login-submit" => {
                if !(origin.starts_with("https://") || origin.starts_with("http://")) {
                    return;
                }
                // «Nunca para este sitio» (persistente) o cerrada con × en esta sesión.
                if self.never_save.contains(&origin) || self.dismissed.contains(&origin) {
                    return;
                }
                let username = Zeroizing::new(take_str(&mut v, "u"));
                let password = Zeroizing::new(take_str(&mut v, "p"));
                if password.is_empty() {
                    return;
                }
                if self.vault.is_unlocked()
                    && self.vault.get(&origin, &username).is_some_and(|c| c.password == *password)
                {
                    return; // ya guardada tal cual
                }
                let state = json!({
                    "mode": "save", "origin": origin, "user": username.as_str(), "vault": self.vault_state(),
                });
                self.pending = Some(Pending { tab, origin, username, password });
                self.show_popup(PopKind::Save, state, false, None);
            }
            _ => {}
        }
    }

    fn on_ui(&mut self, body: String) {
        let body = Zeroizing::new(body);
        let Ok(mut v) = serde_json::from_str::<Value>(&body) else { return };
        let t = v["t"].as_str().unwrap_or("").to_string();
        let id = v["id"].as_u64().unwrap_or(0);
        match t.as_str() {
            "ready" => { trace::log("barra lista (JS cargado, ya acepta clics)"); self.render() }
            "navigate" => {
                let u = take_str(&mut v, "url");
                self.navigate(&u);
            }
            "open-url" => {
                let url = take_str(&mut v, "url");
                trace::log(&format!("CLIC EN MARCADOR/historial -> {url}"));
                if v["newTab"].as_bool().unwrap_or(false) {
                    self.new_tab(&normalize(&url, self.settings.search_template()));
                } else {
                    self.navigate(&url);
                }
            }
            "back" => self.eval_active("history.back()"),
            "forward" => self.eval_active("history.forward()"),
            "reload" => match self.active_view() {
                Some(view) => {
                    let _ = view.reload();
                }
                None => self.activate(self.w.active),
            },
            "new-tab" => self.new_tab(NEW_TAB),
            "reopen-tab" => self.reopen_closed(),
            "close-tab" => self.close_tab(id),
            "select-tab" => {
                if let Some(i) = self.tab_idx(id) {
                    self.activate(i);
                }
            }
            // Pestaña soltada fuera de la barra: a una ventana nueva en ese punto (al terminar el evento).
            "tear-tab" => {
                if self.tab_idx(id).is_some() {
                    let n = |k: &str| v[k].as_f64().unwrap_or(0.0).round() as i32;
                    self.tear = Some(Tear { tab: id, x: n("x"), y: n("y") });
                }
            }
            "move-tab" => {
                if let Some(from) = self.tab_idx(id) {
                    let to = (v["to"].as_u64().unwrap_or(0) as usize).min(self.w.tabs.len() - 1);
                    if from != to {
                        let active_id = self.active_id();
                        let tab = self.w.tabs.remove(from);
                        self.w.tabs.insert(to, tab);
                        self.w.active = self.tab_idx(active_id).unwrap_or(0);
                        self.save_session();
                    }
                    self.render();
                }
            }
            "pin-tab" => {
                if let Some(i) = self.tab_idx(id) {
                    self.w.tabs[i].pinned = !self.w.tabs[i].pinned;
                    self.render();
                    self.save_session();
                }
            }
            "key" => {
                if v["k"].as_str() == Some("w") {
                    self.close_tab(self.active_id());
                }
            }
            "panel" => {
                self.w.panel = v["open"].as_bool().unwrap_or(false);
                if self.w.panel {
                    self.hide_popup();
                }
                self.layout();
                if !self.w.panel {
                    if let Some(view) = self.active_view() {
                        let _ = view.focus();
                    }
                }
            }

            // --- barra de direcciones: sugerencias desde marcadores e historial ---
            "suggest" => {
                let q = take_str(&mut v, "q");
                let (x, w) = (v["x"].as_f64().unwrap_or(110.0), v["w"].as_f64().unwrap_or(600.0));
                self.suggest(&q, x, w);
            }
            "suggest-sel" => {
                if self.w.popup.kind == Some(PopKind::Suggest) {
                    self.popup_call(&format!("pop.select({})", v["sel"].as_i64().unwrap_or(0)));
                }
            }
            "suggest-hide" => {
                if self.w.popup.kind == Some(PopKind::Suggest) {
                    self.hide_popup();
                }
            }

            // --- burbuja ---
            "pop-size" => self.popup_sized(v["h"].as_f64().unwrap_or(120.0)),
            "pop-close" => {
                if self.w.popup.kind == Some(PopKind::Save) {
                    if let Some(p) = self.pending.take() {
                        self.dismissed.insert(p.origin.clone());
                    }
                }
                self.hide_popup();
                if let Some(view) = self.active_view() {
                    let _ = view.focus();
                }
            }
            "menu-toggle" => {
                if self.w.popup.kind == Some(PopKind::Menu) {
                    self.hide_popup();
                } else {
                    let (w, _) = logical_size(&self.w.window);
                    let state = json!({ "mode": "menu", "vault": self.vault_state() });
                    self.show_popup(PopKind::Menu, state, false, Some(((w - 248.0).max(0.0), 240.0)));
                }
            }
            "toolbar-click" => {
                if matches!(self.w.popup.kind, Some(PopKind::Menu | PopKind::Downloads | PopKind::Bar)) {
                    self.hide_popup();
                }
            }
            "vault-ask" => self.login_popup(true),
            "key-click" => {
                if self.w.popup.kind == Some(PopKind::Fill) {
                    self.hide_popup();
                } else {
                    self.login_popup(true);
                }
            }
            "open-panel" => {
                let name = take_str(&mut v, "name");
                if name == "downloads" {
                    // Descargas: burbuja sobre la página (no el panel que tapa todo). Otro clic la cierra.
                    self.toggle_downloads();
                    return;
                }
                self.hide_popup();
                if name == "passwords" && !self.vault.is_unlocked() {
                    let create = !self.vault.exists();
                    self.show_popup(PopKind::Fill, json!({ "mode": "unlock", "create": create, "after": "passwords" }), true, None);
                } else {
                    self.ui_call(&format!("ui.openPanel({})", json!(name)));
                }
            }

            // --- bóveda ---
            "vault-create" | "vault-unlock" => {
                let pw = Zeroizing::new(take_str(&mut v, "pw"));
                let after = take_str(&mut v, "after");
                let r = if t == "vault-create" { self.vault.create(&pw) } else { self.vault.unlock(&pw) };
                self.render();
                if r.is_ok() {
                    self.after_unlock(&after);
                } else {
                    self.pop_result(&r);
                }
            }
            "vault-lock" => {
                self.vault.lock();
                if self.w.popup.kind == Some(PopKind::Menu) {
                    self.hide_popup();
                }
                self.render();
            }
            "vault-list" => self.send_vault_list(),
            "vault-add" => {
                let raw = take_str(&mut v, "origin");
                let origin = origin_of(&if raw.contains("://") { raw } else { format!("https://{raw}") });
                let user = Zeroizing::new(take_str(&mut v, "user"));
                let pass = Zeroizing::new(take_str(&mut v, "pass"));
                let r = if origin == "null" || pass.is_empty() {
                    Err("Indica el sitio y la contraseña".to_string())
                } else {
                    self.vault.upsert(&origin, &user, &pass)
                };
                self.result("add", r);
            }
            "vault-delete" => {
                let (o, u) = (take_str(&mut v, "origin"), take_str(&mut v, "user"));
                let r = self.vault.remove(&o, &u);
                self.result("delete", r);
            }
            "vault-reveal" => {
                let (o, u) = (take_str(&mut v, "origin"), take_str(&mut v, "user"));
                if let Some(c) = self.vault.get(&o, &u) {
                    let js = Zeroizing::new(format!("ui.reveal({}, {}, {})", *js_str(&o), *js_str(&u), *js_str(&c.password)));
                    self.ui_call(&js);
                }
                self.vault.touch();
            }
            "fill" => {
                let u = take_str(&mut v, "user");
                self.fill(&u);
                self.hide_popup();
            }
            "save-login" => {
                let accept = v["accept"].as_bool().unwrap_or(false);
                if !accept && v["never"].as_bool() == Some(true) {
                    if let Some(p) = &self.pending {
                        if !self.never_save.contains(&p.origin) {
                            self.never_save.push(p.origin.clone());
                            self.never_save.sort();
                            store::save(&self.paths.nosave, &self.never_save);
                        }
                    }
                }
                let master = Zeroizing::new(take_str(&mut v, "pw"));
                self.save_login(accept, &master);
            }
            "nosave-remove" => {
                let o = take_str(&mut v, "origin");
                self.never_save.retain(|x| *x != o);
                store::save(&self.paths.nosave, &self.never_save);
                self.render();
            }

            // --- buscar en la página, zoom, ventana privada, navegador predeterminado ---
            "find-open" => self.find_open(),
            "find" => {
                self.find_q = take_str(&mut v, "q");
                let dir = v["dir"].as_i64().unwrap_or(0).clamp(-1, 1);
                self.eval_active(&format!("window.__navFind && window.__navFind({}, {dir})", json!(self.find_q)));
            }
            "zoom-reset" => self.zoom_active(0),
            "zoom-step" => self.zoom_active(v["d"].as_i64().unwrap_or(0)),
            "private" => open_private_window(),
            "default-browser" => {
                let r = defaults::register();
                self.result("default", r);
            }

            // --- marcadores ---
            "bm-toggle" => self.toggle_bookmark(),
            "bm-remove" => {
                let url = take_str(&mut v, "url");
                self.bookmarks.retain(|b| b.url != url);
                store::save(&self.paths.bookmarks, &self.bookmarks);
                self.render();
            }
            // Renombrar y/o cambiar la URL. La URL nueva solo puede ser http(s), como las demás que abre.
            "bm-edit" => {
                let old = take_str(&mut v, "url");
                let title = take_str(&mut v, "title").trim().to_string();
                let mut new_url = take_str(&mut v, "newUrl").trim().to_string();
                if !new_url.contains("://") {
                    new_url = format!("https://{new_url}");
                }
                if !guard::web_url(&new_url) {
                    return;
                }
                // Sin "folder" (panel de marcadores) la carpeta no cambia; una inexistente no se acepta.
                let folder = v.get("folder").and_then(|f| f.as_str()).map(|f| f.to_string());
                let folder = folder.filter(|f| f.is_empty() || self.folders.contains(f));
                if let Some(b) = self.bookmarks.iter_mut().find(|b| b.url == old) {
                    b.title = if title.is_empty() { new_url.clone() } else { title };
                    b.url = new_url;
                    if let Some(f) = folder {
                        b.folder = f;
                    }
                    store::save(&self.paths.bookmarks, &self.bookmarks);
                }
                if self.w.popup.kind == Some(PopKind::Bar) {
                    self.hide_popup();
                }
                self.render();
            }
            // Clic derecho en un marcador (barra o carpeta abierta): burbuja de edición.
            "bm-edit-open" => {
                let url = take_str(&mut v, "url");
                let Some(b) = self.bookmarks.iter().find(|b| b.url == url) else { return };
                let state = json!({ "mode": "bmedit", "url": b.url, "title": b.title, "folder": b.folder, "folders": self.folders });
                let x = v["x"].as_f64().unwrap_or(self.w.popup.x); // sin x: desde otra burbuja, en el mismo lugar
                self.bar_popup(state, x);
            }

            // --- carpetas de marcadores ---
            "folder-open" => {
                let name = take_str(&mut v, "name");
                if !self.folders.contains(&name) {
                    return;
                }
                // Segundo clic en la misma carpeta: se cierra.
                if self.w.popup.kind == Some(PopKind::Bar) && self.w.open_folder.as_deref() == Some(name.as_str()) {
                    self.hide_popup();
                    return;
                }
                let items: Vec<Value> = self
                    .bookmarks
                    .iter()
                    .filter(|b| b.folder == name)
                    .map(|b| json!({ "title": b.title, "url": b.url, "icon": self.favicons.get(&b.url) }))
                    .collect();
                let state = json!({ "mode": "folder", "name": name, "items": items });
                let x = v["x"].as_f64().unwrap_or(self.w.popup.x); // sin x: desde otra burbuja, en el mismo lugar
                self.bar_popup(state, x);
                self.w.open_folder = Some(name);
            }
            "folder-ask" => {
                // Nueva carpeta, o renombrar una ("old"): misma burbuja con un campo.
                let old = take_str(&mut v, "old");
                let state = json!({ "mode": "foldername", "old": old });
                let x = v["x"].as_f64().unwrap_or(self.w.popup.x); // sin x: desde otra burbuja, en el mismo lugar
                self.bar_popup(state, x);
            }
            "folder-save" => {
                let old = take_str(&mut v, "old");
                let name: String = take_str(&mut v, "name").trim().chars().take(60).collect();
                let r = if name.is_empty() {
                    Err("Ponle un nombre a la carpeta".to_string())
                } else if name != old && self.folders.contains(&name) {
                    Err("Ya hay una carpeta con ese nombre".to_string())
                } else {
                    Ok(())
                };
                if r.is_err() {
                    self.pop_result(&r);
                    return;
                }
                if old.is_empty() {
                    self.folders.push(name);
                } else if let Some(f) = self.folders.iter_mut().find(|f| **f == old) {
                    *f = name.clone();
                    for b in self.bookmarks.iter_mut().filter(|b| b.folder == old) {
                        b.folder = name.clone();
                    }
                    store::save(&self.paths.bookmarks, &self.bookmarks);
                }
                store::save(&self.paths.folders, &self.folders);
                self.hide_popup();
                self.render();
            }
            "folder-delete" => {
                // Los marcadores no se pierden: vuelven sueltos a la barra.
                let name = take_str(&mut v, "name");
                self.folders.retain(|f| *f != name);
                for b in self.bookmarks.iter_mut().filter(|b| b.folder == name) {
                    b.folder.clear();
                }
                store::save(&self.paths.folders, &self.folders);
                store::save(&self.paths.bookmarks, &self.bookmarks);
                self.hide_popup();
                self.render();
            }

            // --- importar desde otro navegador ---
            "import" => {
                let what = take_str(&mut v, "what");
                let from = take_str(&mut v, "from");
                let master = Zeroizing::new(take_str(&mut v, "pw"));
                let kinds: &[&str] = if what == "all" { &["bookmarks", "tabs", "history", "passwords"] } else { &[what.as_str()] };
                for k in kinds {
                    let r = self.import_from(&from, k, &master);
                    let payload = json!({ "kind": k, "ok": r.is_ok(), "msg": r.unwrap_or_else(|e| e) });
                    self.ui_call(&format!("ui.importResult({payload})"));
                }
                self.render();
            }

            // --- historial ---
            "history-query" => {
                let q = take_str(&mut v, "q");
                let items: Vec<Value> = self
                    .history
                    .search(&q, 400)
                    .into_iter()
                    .map(|h| json!({ "url": h.url, "title": h.title, "ts": h.ts, "count": h.count }))
                    .collect();
                self.ui_call(&format!("ui.historyList({})", Value::Array(items)));
            }
            "history-remove" => {
                let url = take_str(&mut v, "url");
                self.history.remove(&url);
                self.history.flush();
            }
            "history-clear" => {
                self.history.clear();
                self.history.flush();
                self.ui_call("ui.historyList([])");
            }
            "clear-data" => {
                let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
                let (history, cookies, cache, site) = (flag("history"), flag("cookies"), flag("cache"), flag("site"));
                if history {
                    self.history.clear();
                    self.history.flush();
                }
                if let Err(e) = clear_browsing_data(&self.w.toolbar, history, cookies, cache, site, self.proxy.clone()) {
                    self.result("clear-data", Err(e));
                }
            }

            // --- descargas ---
            "dl-pause" | "dl-resume" | "dl-cancel" => {
                downloads::control(&self.dl_hook.ops, id, &t[3..]);
            }
            "dl-open" | "dl-folder" => {
                if let Some(d) = self.downloads.iter().find(|d| d.id == id) {
                    // Ejecutables y scripts (.exe, .bat, .ps1, .lnk…) no se lanzan: se muestran en la carpeta.
                    if t == "dl-open" && d.state == "done" && !guard::runnable_file(&d.path) {
                        downloads::open_file(&d.path);
                    } else if std::path::Path::new(&d.path).exists() {
                        downloads::show_in_folder(&d.path);
                    } else {
                        downloads::open_file(&self.dl_hook.dir.borrow().display().to_string());
                    }
                }
            }
            "dl-remove" => {
                downloads::control(&self.dl_hook.ops, id, "cancel");
                self.downloads.retain(|d| d.id != id);
                self.save_downloads();
                self.render();
            }
            "dl-clear" => {
                self.downloads.retain(|d| d.state == "progress" || d.state == "paused");
                self.save_downloads();
                self.render();
            }
            "dl-dir" => downloads::open_file(&self.dl_hook.dir.borrow().display().to_string()),

            // --- ventana sin marco ---
            "win-drag" => {
                let _ = self.w.window.drag_window();
            }
            "win-max" => self.w.window.set_maximized(!self.w.window.is_maximized()),
            "win-min" => self.w.window.set_minimized(true),
            "win-close" => self.close_win(),
            "win-resize" => {
                use tao::window::ResizeDirection as D;
                let dir = match v["dir"].as_str().unwrap_or("") {
                    "NorthWest" => D::NorthWest,
                    "NorthEast" => D::NorthEast,
                    _ => D::North,
                };
                let _ = self.w.window.drag_resize_window(dir);
            }

            // --- configuración ---
            "settings-set" => {
                let r = serde_json::from_value::<Settings>(v["settings"].take())
                    .map_err(|e| e.to_string())
                    .and_then(Settings::sanitized);
                let r = r.map(|s| {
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
                });
                self.result("settings", r);
            }
            _ => {}
        }
    }

    fn suggest(&mut self, q: &str, x: f64, w: f64) {
        let q = q.trim();
        if q.is_empty() {
            if self.w.popup.kind == Some(PopKind::Suggest) {
                self.hide_popup();
            }
            self.ui_call("ui.suggestions([])");
            return;
        }
        let first_url = normalize(q, self.settings.search_template());
        let is_search = first_url != q && !first_url.ends_with(&format!("://{q}"));
        let mut items = vec![json!({
            "kind": "s",
            "url": first_url,
            "title": if is_search { format!("Buscar «{q}» en {}", self.settings.search_name()) } else { format!("Ir a {q}") },
        })];
        let mut seen: HashSet<String> = HashSet::new();
        let ql = q.to_lowercase();
        for b in self.bookmarks.iter().filter(|b| format!("{} {}", b.url, b.title).to_lowercase().contains(&ql)).take(3) {
            if seen.insert(b.url.clone()) {
                items.push(json!({ "kind": "b", "url": b.url, "title": b.title }));
            }
        }
        for h in self.history.suggest(q, 8) {
            if items.len() >= 8 {
                break;
            }
            if seen.insert(h.url.clone()) {
                items.push(json!({ "kind": "h", "url": h.url, "title": h.title }));
            }
        }
        let list = Value::Array(items);
        self.ui_call(&format!("ui.suggestions({list})"));
        self.show_popup(PopKind::Suggest, json!({ "mode": "suggest", "items": list, "sel": 0 }), false, Some((x, w)));
    }

    fn fill(&mut self, user: &str) {
        if !self.vault.is_unlocked() {
            return;
        }
        let Some(view) = self.w.tabs.get(self.w.active).and_then(|t| t.view.as_ref()) else { return };
        let Ok(url) = view.url() else { return };
        let origin = origin_of(&url);
        let cred = self.vault.get(&origin, user).or_else(|| self.vault.find(&origin).into_iter().next());
        let Some(c) = cred else { return };
        self.last_fill = Some((self.w.tabs[self.w.active].id, origin.clone(), c.username.clone()));
        // Solo se rellena si el origen ACTUAL de la pestaña coincide con el guardado.
        let js = Zeroizing::new(format!(
            "window.__navFill && window.__navFill({}, {})",
            *js_str(&c.username),
            *js_str(&c.password)
        ));
        let _ = view.evaluate_script(&js);
        let _ = view.focus();
        self.vault.touch();
    }

    fn save_login(&mut self, accept: bool, master: &str) {
        if !accept {
            self.pending = None;
            self.hide_popup();
            return;
        }
        if !self.vault.is_unlocked() {
            let r = if self.vault.exists() { self.vault.unlock(master) } else { self.vault.create(master) };
            if r.is_err() {
                return self.pop_result(&r);
            }
        }
        let r = match self.pending.take() {
            Some(p) => self.vault.upsert(&p.origin, &p.username, &p.password),
            None => Ok(()),
        };
        self.render();
        if r.is_ok() {
            self.popup_call("pop.show({mode:'info', text:'Contraseña guardada en la bóveda cifrada.'})");
        } else {
            self.pop_result(&r);
        }
    }

    /// Importa una categoría desde el navegador `from` (id de `import::SOURCES`). Devuelve el mensaje para mostrar.
    fn import_from(&mut self, from: &str, kind: &str, master: &str) -> Result<String, String> {
        if kind == "passwords-csv" {
            return self.import_password_csv(from, master);
        }
        let browser = import::Browser::locate(from)?;
        let name = browser.source.name;
        match kind {
            "bookmarks" => {
                let mut added = 0;
                for b in browser.bookmarks()? {
                    if !self.bookmarks.iter().any(|x| x.url == b.url) {
                        self.bookmarks.push(b);
                        added += 1;
                    }
                }
                store::save(&self.paths.bookmarks, &self.bookmarks);
                let urls: Vec<String> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
                let icons = self.import_icons(&browser, &urls);
                Ok(format!("{added} marcadores nuevos, {icons} íconos"))
            }
            "tabs" => {
                let t = browser.tabs()?;
                let open: HashSet<String> = self.w.tabs.iter().map(|t| t.live_url()).collect();
                let mut added = 0;
                for st in t.tabs.iter().filter(|st| !open.contains(&st.url)) {
                    let id = self.alloc_id();
                    // Quedan suspendidas: no cargan hasta que se abren.
                    self.w.tabs.push(Tab::new(id, &st.url, &st.title, st.pinned));
                    added += 1;
                }
                // Si solo había una pestaña en blanco, se reemplaza.
                if added > 0 && self.w.tabs.len() > added && self.w.tabs[0].url == NEW_TAB && self.w.tabs.len() - added == 1 {
                    let id = self.w.tabs[0].id;
                    self.close_tab(id);
                }
                self.save_session();
                let urls: Vec<String> = self.w.tabs.iter().map(|t| t.url.clone()).collect();
                self.import_icons(&browser, &urls);
                let note = if t.stale { format!(" (de la sesión anterior: {name} está abierto)") } else { String::new() };
                Ok(format!("{added} pestañas abiertas{note}"))
            }
            "history" => {
                let items = browser.history(history::MAX_ITEMS)?;
                let n = self.history.import(items.into_iter().map(|h| history::Visit {
                    url: h.url,
                    title: h.title,
                    ts: h.ts,
                    count: h.count,
                }));
                self.history.flush();
                Ok(format!("{n} páginas nuevas en el historial"))
            }
            "passwords" => {
                let p = browser.passwords()?;
                if p.logins.is_empty() && p.locked > 0 {
                    return Err(format!(
                        "{name} protege sus {} contraseñas con cifrado propio (v20): usa «Contraseñas desde CSV»",
                        p.locked
                    ));
                }
                self.ensure_vault(master)?;
                let (added, updated) = self
                    .vault
                    .import(p.logins.iter().map(|l| (l.origin.as_str(), l.username.as_str(), l.password.as_str())))?;
                let mut msg = format!("{added} contraseñas nuevas, {updated} actualizadas");
                if p.locked > 0 {
                    msg.push_str(&format!(
                        ". {} están protegidas por {name} y no se pueden leer desde fuera: expórtalas desde \
                         {} (Exportar contraseñas) a Descargas y usa «Contraseñas desde CSV»",
                        p.locked, browser.source.passwords_page
                    ));
                }
                Ok(msg)
            }
            _ => Err("Opción de importación desconocida".into()),
        }
    }

    /// Trae del otro navegador los íconos que falten para estas URLs. Devuelve cuántos se agregaron.
    fn import_icons(&mut self, browser: &import::Browser, urls: &[String]) -> usize {
        let hosts: HashSet<String> = urls.iter().filter(|u| !self.favicons.has(u)).filter_map(|u| favicons::key(u)).collect();
        if hosts.is_empty() {
            return 0;
        }
        let Ok(found) = browser.favicons(&hosts) else { return 0 };
        let n = found.iter().filter(|(h, png)| self.favicons.set(&format!("https://{h}/"), png)).count();
        self.favicons.flush();
        n
    }

    fn import_password_csv(&mut self, from: &str, master: &str) -> Result<String, String> {
        let path = import::find_password_csv(&self.dl_hook.dir.borrow()).ok_or_else(|| {
            let page = import::SOURCES.iter().find(|s| s.id == from).map_or("el otro navegador", |s| s.passwords_page);
            format!("No hay un CSV de contraseñas en {}. Expórtalo desde {page}", self.dl_hook.dir.borrow().display())
        })?;
        self.ensure_vault(master)?;
        let logins = import::read_password_csv(&path)?;
        let (added, updated) = self
            .vault
            .import(logins.iter().map(|l| (l.origin.as_str(), l.username.as_str(), l.password.as_str())))?;
        drop(logins);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        import::shred(&path)?;
        Ok(format!("{added} contraseñas nuevas, {updated} actualizadas desde «{name}» (el CSV se borró)"))
    }

    /// Desbloquea (o crea) la bóveda con la contraseña maestra escrita en el panel.
    fn ensure_vault(&mut self, master: &str) -> Result<(), String> {
        if self.vault.is_unlocked() {
            return Ok(());
        }
        if master.is_empty() {
            return Err("Escribe la contraseña maestra de la bóveda".into());
        }
        if self.vault.exists() { self.vault.unlock(master) } else { self.vault.create(master) }
    }

    fn send_vault_list(&mut self) {
        let items: Vec<Value> = self
            .vault
            .list()
            .into_iter()
            .map(|(origin, user)| json!({ "origin": origin, "user": user }))
            .collect();
        self.vault.touch();
        self.ui_call(&format!("ui.vaultList({})", Value::Array(items)));
    }

    fn toggle_bookmark(&mut self) {
        let url = self.current_url();
        if url.is_empty() || url == NEW_TAB {
            return;
        }
        let key = bm_key(&url);
        if self.is_bookmarked(&url) {
            self.bookmarks.retain(|b| bm_key(&b.url) != key);
        } else {
            let title = self.w.tabs[self.w.active].title.clone();
            let url = clean_url(&url);
            self.bookmarks.push(Bookmark { title: if title.is_empty() { url.clone() } else { title }, url, folder: String::new() });
        }
        store::save(&self.paths.bookmarks, &self.bookmarks);
        self.render();
    }

    fn is_bookmarked(&self, url: &str) -> bool {
        let key = bm_key(url);
        self.bookmarks.iter().any(|b| bm_key(&b.url) == key)
    }

    /// Marcador guardado mientras la página cargaba (título = URL): toma el título real cuando llega.
    fn fix_bookmark_title(&mut self, url: &str, title: &str) {
        if title.is_empty() {
            return;
        }
        let key = bm_key(url);
        let mut changed = false;
        for b in self.bookmarks.iter_mut().filter(|b| bm_key(&b.url) == key) {
            if b.title == b.url || b.title.is_empty() || !b.title.contains(' ') && b.url.contains(b.title.as_str()) {
                b.title = title.to_string();
                changed = true;
            }
        }
        if changed {
            store::save(&self.paths.bookmarks, &self.bookmarks);
        }
    }

    /// Tema en todas las ventanas.
    fn apply_theme(&mut self) {
        self.for_each_win(|app| app.apply_theme_win());
    }

    fn apply_theme_win(&self) {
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
    fn bg_color(&self) -> (u8, u8, u8, u8) {
        theme_bg(&self.settings.theme, &self.w.window)
    }

    fn vault_state(&self) -> &'static str {
        if !self.vault.exists() {
            "none"
        } else if self.vault.is_unlocked() {
            "unlocked"
        } else {
            "locked"
        }
    }

    fn result(&self, action: &str, r: Result<(), String>) {
        self.render(); // primero el estado nuevo, luego el resultado
        let payload = json!({ "action": action, "ok": r.is_ok(), "error": r.err() });
        self.ui_call(&format!("ui.result({payload})"));
    }

    fn render(&self) {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return };
        let url = self.current_url();
        let origin = origin_of(&url);
        let tabs: Vec<Value> = self
            .w
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "id": t.id, "title": t.title, "url": t.url, "active": i == self.w.active,
                    "pinned": t.pinned, "icon": self.favicons.get(&t.url), "suspended": t.view.is_none() && i != self.w.active, "loading": t.loading,
                })
            })
            .collect();
        let engines: Vec<Value> = store::ENGINES.iter().map(|e| json!({ "id": e.0, "name": e.1 })).collect();
        let state = json!({
            "tabs": tabs,
            "url": if tab.url == NEW_TAB { String::new() } else { url.clone() },
            "bookmarked": self.is_bookmarked(&url),
            "bookmarks": self.bookmarks.iter().map(|b| json!({ "title": b.title, "url": b.url, "folder": b.folder, "icon": self.favicons.get(&b.url) })).collect::<Vec<_>>(),
            "folders": self.folders,
            "vault": self.vault_state(),
            "creds": self.creds_for(&origin),
            "downloads": self.downloads.iter().take(100).collect::<Vec<_>>(),
            "dlDir": self.dl_hook.dir.borrow().display().to_string(),
            "settings": self.settings,
            "maximized": self.w.maximized,
            "engines": engines,
            "browsers": import::installed().iter().map(|s| json!({ "id": s.id, "name": s.name, "page": s.passwords_page })).collect::<Vec<_>>(),
            "private": self.private,
            "zoom": tab.zoom,
            "neverSave": self.never_save,
        });
        self.ui_call(&format!("ui.render({state})"));
        self.popup_call(&format!("pop.accent({})", json!(self.settings.accent)));
        // Burbuja de descargas abierta: se refresca con el progreso.
        if self.w.popup.kind == Some(PopKind::Downloads) {
            self.popup_call(&format!("pop.update({})", self.downloads_state()));
        }
    }

    fn ui_call(&self, js: &str) {
        let _ = self.w.toolbar.evaluate_script(&format!("window.ui && {js}"));
    }

    fn update_title(&self) {
        let t = self.w.tabs.get(self.w.active).map(|t| t.title.as_str()).unwrap_or("");
        let app = if self.private { "Duckint (privada)" } else { "Duckint" };
        self.w.window.set_title(&if t.is_empty() { app.to_string() } else { format!("{t} — {app}") });
    }

    fn save_session(&self) {
        if self.private {
            return; // la ventana privada no deja sesión que restaurar
        }
        let tabs = |w: &Win| -> Vec<SessionTab> {
            w.tabs.iter().map(|t| SessionTab { url: t.live_url(), title: t.title.clone(), pinned: t.pinned }).collect()
        };
        // La ventana de trabajo va como principal; las demás, en `windows`.
        let s = Session {
            tabs: tabs(&self.w),
            active: self.w.active,
            bounds: win_bounds(&self.w.window),
            maximized: self.w.window.is_maximized(),
            windows: self
                .others
                .iter()
                .map(|o| store::SessionWin {
                    tabs: tabs(o),
                    active: o.active,
                    bounds: win_bounds(&o.window),
                    maximized: o.window.is_maximized(),
                })
                .collect(),
        };
        store::save(&self.paths.session, &s);
    }

    fn save_downloads(&self) {
        let done: Vec<&Download> = self.downloads.iter().take(100).collect();
        store::save(&self.paths.downloads, &done);
    }

    fn housekeeping(&mut self) {
        let mut changed = false;
        let suspend = self.settings.suspend_minutes;
        let downloading: HashSet<u64> = self.dl_tab.values().copied().collect();
        // Con poca RAM libre en el PC se suspende antes, para que la pestaña activa no tenga que paginar.
        let free_mb = available_memory_mb();
        let low_memory = free_mb.is_some_and(|mb| mb < LOW_MEMORY_MB);
        if self.spare.is_some() && free_mb.is_some_and(|mb| mb < SPARE_MIN_FREE_MB) {
            self.spare = None; // se libera la vista de reserva; Ctrl+T creará la vista en el momento
            trace::log("poca RAM libre: se descarta la pestaña de reserva");
        } else if self.spare.is_none() && free_mb.is_some_and(|mb| mb >= SPARE_MIN_FREE_MB) {
            self.schedule_spare(Duration::from_secs(1)); // volvió a haber RAM de sobra
        }
        if suspend > 0 || low_memory {
            let normal = if suspend > 0 { Duration::from_secs(suspend * 60) } else { Duration::MAX };
            let after = if low_memory { normal.min(LOW_MEMORY_SUSPEND) } else { normal };
            // Cada ventana suspende sus pestañas de fondo; la activa de cada una queda viva.
            let mut win_changed = Vec::new();
            self.for_each_win(|app| {
                let c = app.suspend_idle(after, &downloading);
                win_changed.push(c);
                if c {
                    app.render();
                }
            });
            changed = win_changed.contains(&true);
        }
        if self.vault.is_unlocked() && self.vault.idle_for() >= Duration::from_secs(self.settings.autolock_minutes * 60) {
            self.vault.lock();
            self.for_each_win(|app| app.render()); // el candado de la bóveda está en todas las barras
        }
        self.history.flush();
        self.favicons.flush();
        if changed {
            self.save_session(); // las suspendidas guardan la página donde quedaron
        }
        // Foto del estado cada ~5 minutos (10 vueltas de 30 s).
        if trace::TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 10 == 0 {
            let total = self.all_tabs().count();
            let live = self.all_tabs().filter(|t| t.view.is_some()).count();
            trace::log(&format!(
                "estado: {} ventanas, {total} pestañas ({live} vivas, {} suspendidas), RAM libre {} MB, bloqueos de anuncios {} / {} peticiones revisadas",
                self.others.len() + 1,
                total - live,
                available_memory_mb().unwrap_or(0),
                trace::BLOCKED.load(std::sync::atomic::Ordering::Relaxed),
                trace::CHECKED.load(std::sync::atomic::Ordering::Relaxed),
            ));
        }
        self.next_tick = Instant::now() + HOUSEKEEPING_EVERY;
    }

    /// Suspende (destruye la vista de) las pestañas de fondo de la ventana de trabajo sin uso hace `after`.
    fn suspend_idle(&mut self, after: Duration, downloading: &HashSet<u64>) -> bool {
        let mut changed = false;
        let active = self.w.active;
        for (i, t) in self.w.tabs.iter_mut().enumerate() {
            let eligible = i != active
                && !t.pinned
                && !t.in_call // Meet/Teams: suspenderla corta la llamada
                && t.view.is_some()
                && !downloading.contains(&t.id)
                && t.last_active.elapsed() >= after;
            if !eligible || t.view.as_ref().is_some_and(playing_audio) {
                continue; // no cortar música/videos de fondo
            }
            t.url = t.live_url(); // la página donde quedó, no la de la carga inicial
            t.restore = t.scroll_y > 0.0 || t.media_t > 5.0;
            let dt = Instant::now();
            t.view = None; // destruye el renderer de la pestaña
            trace::log(&format!("suspender (destruir vista) {} ms: {}", dt.elapsed().as_millis(), t.url));
            self.adblock_hooked.remove(&t.id);
            t.loading = false;
            changed = true;
        }
        changed
    }
}

/// Opciones que deben ser iguales en todas las vistas del perfil (WebView2 rechaza crear una vista
/// con opciones de entorno distintas a las del resto).
struct ViewOpts {
    private: bool,
    /// Aceleración por hardware (configuración); se lee al arrancar.
    gpu: bool,
}

/// Lo que wry pone por defecto (al pasar argumentos propios se reemplaza, así que se repite) más dos
/// ahorros de memoria: sin caché atrás/adelante (la página anterior no queda congelada en RAM) y sin
/// el renderer vacío que Chromium deja listo de antemano. Todas las vistas usan los mismos argumentos:
/// WebView2 rechaza vistas de un mismo perfil con argumentos distintos.
const BROWSER_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,BackForwardCache,SpareRendererForSitePerProcess";

const PRIVATE_PREFIX: &str = "Duckint-privada-";

fn web_builder<'a>(ctx: &'a mut WebContext, opts: &ViewOpts) -> WebViewBuilder<'a> {
    let b = WebViewBuilder::new_with_web_context(ctx).with_incognito(opts.private);
    if opts.gpu {
        b.with_additional_browser_args(BROWSER_ARGS)
    } else {
        // Sin GPU: todo (incluido el video) lo dibuja y decodifica la CPU.
        b.with_additional_browser_args(&format!("{BROWSER_ARGS} --disable-gpu"))
    }
}

/// Borra perfiles de ventanas privadas que quedaron de ejecuciones anteriores (su proceso ya no existe).
fn cleanup_private_dirs() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(PRIVATE_PREFIX).and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid != std::process::id() && !process_alive(pid) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn process_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        alive
    }
}

/// Ventana privada: otro proceso de Duckint con `--private` (perfil temporal InPrivate).
fn open_private_window() {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--private");
        if let Some(h) = std::env::var_os("NAVEGADOR_HOME") {
            cmd.env("NAVEGADOR_HOME", h);
        }
        let _ = cmd.spawn();
    }
}

/// Factor de zoom siguiente/anterior en la escala de Ctrl+±.
fn zoom_step(cur: f64, dir: i64) -> f64 {
    match dir {
        0 => 1.0,
        d if d > 0 => ZOOM_STEPS.iter().copied().find(|z| *z > cur + 0.001).unwrap_or(cur),
        _ => ZOOM_STEPS.iter().rev().copied().find(|z| *z < cur - 0.001).unwrap_or(cur),
    }
}

/// RAM física disponible en Windows, en MB.
fn available_memory_mb() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some(m.ullAvailPhys / (1024 * 1024))
}

/// Avisa cada cambio de zoom de la vista (Ctrl+rueda, Ctrl+±, Ctrl+0 o `zoom()`).
fn hook_zoom(view: &WebView, proxy: EventLoopProxy<UserEvent>, tab: u64) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;
    use webview2_com::ZoomFactorChangedEventHandler;
    let controller = view.controller();
    let handler = ZoomFactorChangedEventHandler::create(Box::new(move |sender: Option<ICoreWebView2Controller>, _| {
        if let Some(c) = sender {
            let mut factor = 1.0;
            unsafe { c.ZoomFactor(&mut factor)? };
            let _ = proxy.send_event(UserEvent::Zoom { tab, factor });
        }
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        let _ = controller.add_ZoomFactorChanged(&handler, &mut token);
    }
}

fn hook_fullscreen(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, proxy: EventLoopProxy<UserEvent>, tab: u64) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
    let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender: Option<ICoreWebView2>, _| {
        if let Some(w) = sender {
            let mut on = Default::default();
            unsafe { w.ContainsFullScreenElement(&mut on)? };
            let _ = proxy.send_event(UserEvent::FullScreen { tab, on: on.as_bool() });
        }
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        let _ = webview.add_ContainsFullScreenElementChanged(&handler, &mut token);
    }
}

/// Diagnóstico: registra en el trace cuando un proceso de WebView2 (red, GPU, renderer…) falla.
fn hook_process_failed(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, tab: u64) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::ProcessFailedEventHandler;
    use windows::core::Interface;
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, args: Option<ICoreWebView2ProcessFailedEventArgs>| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        unsafe { args.ProcessFailedKind(&mut kind)? };
        let (mut reason, mut code, mut desc) = (COREWEBVIEW2_PROCESS_FAILED_REASON::default(), 0i32, String::new());
        if let Ok(a2) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
            unsafe {
                let _ = a2.Reason(&mut reason);
                let _ = a2.ExitCode(&mut code);
                let mut p = windows::core::PWSTR::null();
                if a2.ProcessDescription(&mut p).is_ok() {
                    desc = webview2_com::take_pwstr(p);
                }
            }
        }
        trace::log(&format!(
            "PROCESO WEBVIEW2 FALLÓ (pestaña id={tab}): tipo={} razón={} código={code} {desc}",
            kind.0, reason.0
        ));
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        let _ = webview.add_ProcessFailed(&handler, &mut token);
    }
    // Navegaciones que fallan (sin red, DNS, certificado, cancelada…): el código dice por qué.
    let nav = webview2_com::NavigationCompletedEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2NavigationCompletedEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let mut ok = windows::core::BOOL::default();
            unsafe { args.IsSuccess(&mut ok)? };
            if !ok.as_bool() {
                let mut st = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                unsafe { args.WebErrorStatus(&mut st)? };
                let http = args
                    .cast::<ICoreWebView2NavigationCompletedEventArgs2>()
                    .ok()
                    .and_then(|a| {
                        let mut c = 0i32;
                        unsafe { a.HttpStatusCode(&mut c).ok().map(|_| c) }
                    })
                    .unwrap_or(0);
                trace::log(&format!(
                    "NAVEGACIÓN FALLÓ id={tab}: error web={} ({}) http={http}",
                    st.0,
                    web_error_name(st.0)
                ));
            }
            Ok(())
        },
    ));
    let mut token = 0i64;
    unsafe {
        let _ = webview.add_NavigationCompleted(&nav, &mut token);
    }
}

fn web_error_name(c: i32) -> &'static str {
    match c {
        1 => "certificado: nombre no coincide",
        2 => "certificado vencido",
        3 => "certificado de cliente con errores",
        4 => "certificado revocado",
        5 => "certificado inválido",
        6 => "servidor no responde",
        7 => "tiempo agotado",
        8 => "error del servidor",
        9 => "conexión abortada",
        10 => "conexión reiniciada",
        11 => "SIN CONEXIÓN a internet",
        12 => "no se pudo conectar",
        13 => "DNS: host no encontrado",
        14 => "cancelada (otra navegación o el navegador)",
        15 => "redirección inválida",
        16 => "error inesperado",
        17 => "requiere credenciales",
        18 => "requiere proxy con credenciales",
        0 => "desconocido",
        _ => "otro",
    }
}

/// Trae una vista al frente (las vistas creadas después quedan encima en el orden Z).
fn raise(view: &WebView) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    unsafe {
        let mut h = HWND::default();
        if view.controller().ParentWindow(&mut h).is_ok() {
            let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Mensajes de content.js (chrome.webview.postMessage) sin pasar por el `window.ipc` de wry.
/// Solo el documento principal: los iframes van por otro evento (FrameWebMessageReceived).
fn hook_messages(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, proxy: EventLoopProxy<UserEvent>, tab: u64) {
    use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
    use windows::core::PWSTR;
    let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            // El origen lo entrega WebView2 (Source del mensaje); la página no lo puede falsificar.
            let mut p = PWSTR::null();
            args.Source(&mut p)?;
            let src = take_pwstr(p);
            let mut p = PWSTR::null();
            if args.TryGetWebMessageAsString(&mut p).is_ok() {
                let body = take_pwstr(p);
                let _ = proxy.send_event(UserEvent::Content { tab, src, body });
            }
        }
        Ok(())
    }));
    let mut tok = Default::default();
    unsafe {
        let _ = webview.add_WebMessageReceived(&handler, &mut tok);
    }
}

/// Borra datos del perfil de WebView2 (compartido por todas las pestañas). Asíncrono: al
/// terminar llega `UserEvent::Cleared`. Las contraseñas de la bóveda no viven aquí.
fn clear_browsing_data(
    view: &WebView,
    history: bool,
    cookies: bool,
    cache: bool,
    site: bool,
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    let mut k = 0;
    if history {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0;
    }
    if cookies {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0;
    }
    if cache {
        // Caché HTTP + service workers: lo que rompe Drive/Docs ("borrando los recursos de aplicaciones").
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS.0;
    }
    if site {
        k |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0;
    }
    if k == 0 {
        let _ = proxy.send_event(UserEvent::Cleared(Ok(())));
        return Ok(());
    }
    let profile = view
        .webview()
        .cast::<ICoreWebView2_13>()
        .and_then(|wv| unsafe { wv.Profile() })
        .and_then(|p| p.cast::<ICoreWebView2Profile2>())
        .map_err(|_| "Esta versión de WebView2 no permite borrar datos; actualiza WebView2 Runtime.".to_string())?;
    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
        let r = hr.map_err(|e| format!("No se pudieron borrar los datos: {e}"));
        let _ = proxy.send_event(UserEvent::Cleared(r));
        Ok(())
    }));
    unsafe { profile.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(k), &done) }
        .map_err(|e| format!("No se pudieron borrar los datos: {e}"))
}

/// Pestaña que pasa a segundo plano: memoria baja, salvo si suena algo o está en llamada.
/// Con MemoryUsageLevel::Low WebView2 purga el reproductor del renderer; al volver, Netflix
/// lo rearma y, sin gesto del usuario, la política de autoplay solo le deja seguir en silencio.
fn background_memory(view: &WebView, in_call: bool) {
    if in_call || playing_audio(view) {
        trace::log("segundo plano con audio/llamada: se deja en memoria normal");
        return;
    }
    let _ = view.set_memory_usage_level(MemoryUsageLevel::Low);
}

/// ¿La pestaña está reproduciendo audio? (no se suspende, igual que en Chrome)
fn playing_audio(view: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::{Interface, BOOL};
    let Ok(wv) = view.webview().cast::<ICoreWebView2_8>() else { return false };
    let mut b = BOOL(0);
    unsafe { wv.IsDocumentPlayingAudio(&mut b).is_ok() && b.as_bool() }
}

/// Esquinas redondeadas de la ventana principal (Windows 11).
fn round_window(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    let pref = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(window.hwnd() as _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Recorta una vista hija con esquinas redondeadas (las ventanas hijas no reciben las esquinas de DWM).
fn round_view(view: &WebView, w: f64, h: f64, radius: f64) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    unsafe {
        let mut hwnd = HWND::default();
        if view.controller().ParentWindow(&mut hwnd).is_ok() {
            let r = (radius * 2.0).round() as i32;
            let rgn = CreateRoundRectRgn(0, 0, w.round() as i32 + 1, h.round() as i32 + 1, r, r);
            SetWindowRgn(hwnd, Some(rgn), true); // la región pasa a ser del sistema
        }
    }
}

fn wry_theme(t: &str) -> wry::Theme {
    match t {
        "light" => wry::Theme::Light,
        "dark" => wry::Theme::Dark,
        _ => wry::Theme::Auto,
    }
}

/// Color de fondo según el tema elegido ("system" sigue el modo claro/oscuro de Windows).
fn theme_bg(t: &str, window: &Window) -> (u8, u8, u8, u8) {
    let dark = match t {
        "dark" => true,
        "light" => false,
        _ => window.theme() == tao::window::Theme::Dark,
    };
    if dark { (0x1f, 0x21, 0x25, 255) } else { (255, 255, 255, 255) }
}

fn tao_theme(t: &str) -> Option<tao::window::Theme> {
    match t {
        "light" => Some(tao::window::Theme::Light),
        "dark" => Some(tao::window::Theme::Dark),
        _ => None,
    }
}

fn logical_size(window: &Window) -> (f64, f64) {
    let s = window.inner_size().to_logical::<f64>(window.scale_factor());
    (s.width, s.height)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

fn origin_of(u: &str) -> String {
    url::Url::parse(u).map(|u| u.origin().ascii_serialization()).unwrap_or_else(|_| "null".into())
}

/// Parámetros de rastreo o temporales que algunos sitios agregan y quitan solos (YouTube pone
/// `themeRefresh=1` mientras carga): no hacen que la página sea otra.
fn noise_param(k: &str) -> bool {
    k.starts_with("utm_") || matches!(k, "themeRefresh" | "fbclid" | "gclid" | "msclkid" | "si" | "igshid" | "ref_src")
}

/// URL sin #fragmento ni parámetros de ruido: la que se guarda como marcador.
fn clean_url(u: &str) -> String {
    let Ok(mut p) = url::Url::parse(u) else { return u.to_string() };
    p.set_fragment(None);
    if p.query().is_some() {
        let keep: Vec<(String, String)> = p.query_pairs().filter(|(k, _)| !noise_param(k)).map(|(k, v)| (k.into(), v.into())).collect();
        if keep.is_empty() {
            p.set_query(None);
        } else {
            p.query_pairs_mut().clear().extend_pairs(keep);
        }
    }
    p.to_string()
}

/// Clave para decidir si dos URLs son el mismo marcador: además ignora "www." y la "/" final.
fn bm_key(u: &str) -> String {
    let c = clean_url(u);
    let Ok(p) = url::Url::parse(&c) else { return c };
    let host = p.host_str().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
    let q = p.query().map(|q| format!("?{q}")).unwrap_or_default();
    let port = p.port().map(|n| format!(":{n}")).unwrap_or_default();
    format!("{}://{}{}{}{}", p.scheme(), host, port, p.path().trim_end_matches('/'), q)
}

fn take_str(v: &mut Value, k: &str) -> String {
    match v.get_mut(k) {
        Some(Value::String(s)) => std::mem::take(s),
        _ => String::new(),
    }
}

fn js_str(s: &str) -> Zeroizing<String> {
    Zeroizing::new(serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()))
}

/// Texto de la barra de direcciones → URL (o búsqueda con la plantilla del buscador, que lleva %s).
fn normalize(input: &str, search: &str) -> String {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();
    if ["http://", "https://", "about:", "file:", "edge:", "data:"].iter().any(|p| lower.starts_with(p)) {
        return s.to_string();
    }
    let host = lower.split(['/', ':']).next().unwrap_or("");
    let is_local = host == "localhost" || host.parse::<std::net::Ipv4Addr>().is_ok();
    if !s.contains(' ') && (is_local || host.contains('.')) {
        return format!("{}{s}", if is_local { "http://" } else { "https://" });
    }
    let q: String = url::form_urlencoded::byte_serialize(s.as_bytes()).collect();
    search.replace("%s", &q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_keys() {
        let yt = "https://www.youtube.com/results?search_query=rust";
        assert_eq!(bm_key(yt), bm_key("https://www.youtube.com/results?search_query=rust&themeRefresh=1"));
        assert_eq!(clean_url("https://www.youtube.com/results?search_query=rust&themeRefresh=1"), yt);
        assert_eq!(bm_key("https://github.com/"), bm_key("https://www.github.com"));
        assert_eq!(bm_key("https://a.com/x#top"), bm_key("https://a.com/x/?utm_source=t"));
        assert_ne!(bm_key("https://www.youtube.com/watch?v=1"), bm_key("https://www.youtube.com/watch?v=2"));
        assert_ne!(bm_key("http://localhost:3000/"), bm_key("http://localhost:8080/"));
        assert_eq!(clean_url("https://a.com/?utm_source=x"), "https://a.com/");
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

