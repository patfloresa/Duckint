//! Ventanas: crearlas, elegir la del evento, ubicar sus vistas y la pantalla completa.

use super::*;

/// Crea una ventana sin marco con su barra y su burbuja. `bounds`: posición y tamaño físicos (de la
/// sesión o de dónde se soltó una pestaña); sin ellos, el tamaño de siempre donde lo ponga Windows.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_win(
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
        .with_navigation_handler(guard::chrome_nav_once())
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
        .with_navigation_handler(guard::chrome_nav_once())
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
    for v in [&toolbar, &popup_view] {
        let p = proxy.clone();
        keys::hook(&v.controller(), true, move |key| {
            let _ = p.send_event(UserEvent::WinKey { win: wid, key });
        });
    }
    let p = proxy.clone();
    hook_got_focus(&toolbar, move || {
        let _ = p.send_event(UserEvent::BarFocus(wid));
    });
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
        bar_focus: false,
        maximized: false,
        window,
    }
}

/// ¿El punto (físico) cae en algún monitor? Una ventana guardada en un monitor que ya no está
/// conectado se deja donde la ponga Windows.
pub(super) fn on_some_monitor(target: &EventLoopWindowTarget<UserEvent>, x: i32, y: i32) -> bool {
    target.available_monitors().any(|m| {
        let (p, s) = (m.position(), m.size());
        x + 40 >= p.x && x + 40 < p.x + s.width as i32 && y + 10 >= p.y && y + 10 < p.y + s.height as i32
    })
}

/// Posición y tamaño físicos de una ventana, para la sesión (sin maximizar: el tamaño normal no se
/// puede leer mientras está maximizada, así que se guarda lo que haya y la marca de maximizada).
pub(super) fn win_bounds(w: &Window) -> Option<(i32, i32, u32, u32)> {
    if w.is_minimized() {
        return None;
    }
    let p = w.outer_position().ok()?;
    let s = w.inner_size();
    Some((p.x, p.y, s.width, s.height))
}

pub(super) fn logical_size(window: &Window) -> (f64, f64) {
    let s = window.inner_size().to_logical::<f64>(window.scale_factor());
    (s.width, s.height)
}

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

impl App {
    /// Deja como ventana de trabajo (`self.w`) la de este id. Falso si ya no existe.
    pub(super) fn select_win(&mut self, id: WindowId) -> bool {
        if self.w.window.id() == id {
            return true;
        }
        let Some(i) = self.others.iter().position(|o| o.window.id() == id) else { return false };
        std::mem::swap(&mut self.w, &mut self.others[i]);
        true
    }

    /// Deja como ventana de trabajo la que tiene esta pestaña. Falso si la pestaña ya no existe.
    pub(super) fn select_tab_win(&mut self, tab: u64) -> bool {
        if self.w.tabs.iter().any(|t| t.id == tab) {
            return true;
        }
        let Some(i) = self.others.iter().position(|o| o.tabs.iter().any(|t| t.id == tab)) else { return false };
        std::mem::swap(&mut self.w, &mut self.others[i]);
        true
    }

    /// Ventana que recibe lo que no es de ninguna en particular (enlaces externos, avisos).
    pub(super) fn select_focused(&mut self) {
        let f = self.focused;
        if !self.select_win(f) {
            self.focused = self.w.window.id();
        }
    }

    /// Todas las pestañas de todas las ventanas.
    pub(super) fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.w.tabs.iter().chain(self.others.iter().flat_map(|o| o.tabs.iter()))
    }

    /// Aplica `f` a cada ventana (cada una pasa por `self.w`); al final queda la que estaba.
    pub(super) fn for_each_win(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        for i in 0..self.others.len() {
            std::mem::swap(&mut self.w, &mut self.others[i]);
            f(self);
            std::mem::swap(&mut self.w, &mut self.others[i]);
        }
    }

    /// Cierra la ventana de trabajo con sus pestañas. Si era la última, se sale.
    pub(super) fn close_win(&mut self) {
        if self.others.is_empty() {
            self.quit = true;
            return;
        }
        let ids: Vec<u64> = self.w.tabs.iter().map(|t| t.id).collect();
        let next = self.others.pop().expect("hay otra ventana");
        let old = std::mem::replace(&mut self.w, next);
        trace::log(&format!("cerrar ventana con {} pestañas", old.tabs.len()));
        self.drop_win(old);
        for id in ids {
            self.forget_tab(id);
        }
        self.focused = self.w.window.id();
        self.w.window.set_focus();
        self.render();
        self.save_session();
    }

    /// Destruye una ventana que ya no es la de trabajo: sus vistas y luego ella.
    pub(super) fn drop_win(&mut self, old: Win) {
        use tao::platform::windows::WindowExtWindows;
        // La vista de reserva pudo armarse dentro de esa ventana y se iría con ella.
        if self.spare.as_ref().is_some_and(|(_, v)| v.reparent(self.w.window.hwnd() as isize).is_err()) {
            self.spare = None;
            self.schedule_spare(Duration::from_secs(1));
        }
        drop(old);
    }

    /// Zona de la página (x, y, ancho, alto en unidades lógicas).
    pub(super) fn content_box(&self) -> (f64, f64, f64, f64) {
        let (w, h) = logical_size(&self.w.window);
        if self.w.fullscreen.is_some() {
            return (0.0, 0.0, w, h);
        }
        (0.0, TOOLBAR_H, w, (h - TOOLBAR_H).max(0.0))
    }

    pub(super) fn content_rect(&self) -> Rect {
        let (x, y, w, h) = self.content_box();
        rect(x, y, w, h)
    }

    /// Ubica la vista de una pestaña en la zona de la página.
    pub(super) fn place_page(&self, v: &WebView) {
        let _ = v.set_bounds(self.content_rect());
    }

    /// Pantalla completa pedida por la página (YouTube, reproductores…): ventana a todo el monitor,
    /// sin barra, y la página ocupando todo. Al salir (Esc o el botón del reproductor) vuelve como estaba.
    pub(super) fn on_fullscreen(&mut self, tab: u64, on: bool) {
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

    pub(super) fn layout(&mut self) {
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

    /// Al volver a la ventana (Alt+Tab, barra de tareas) Windows deja el foco en el marco, no en
    /// WebView2: sin esto no llegan teclas ni atajos hasta hacer clic.
    pub(super) fn restore_focus(&self) {
        use tao::platform::windows::WindowExtWindows;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetFocus, VK_LBUTTON};
        let (focus, clicking) = unsafe { (GetFocus(), GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0) };
        // Ya lo tiene una vista, o se volvió con un clic (que pone el foco donde corresponde).
        if focus.0 as isize != self.w.window.hwnd() as isize || clicking {
            return;
        }
        let blank = self.w.tabs.get(self.w.active).is_some_and(|t| t.url == NEW_TAB);
        let view = if self.w.popup.kind.is_some() && self.w.popup.focus {
            Some(&self.w.popup_view)
        } else if self.w.bar_focus || self.w.panel || blank {
            Some(&self.w.toolbar)
        } else {
            self.active_view()
        };
        if let Some(v) = view {
            let _ = v.focus();
        }
    }

    pub(super) fn update_title(&self) {
        let t = self.w.tabs.get(self.w.active).map(|t| t.title.as_str()).unwrap_or("");
        let app = if self.private { "Duckint (privada)" } else { "Duckint" };
        self.w.window.set_title(&if t.is_empty() { app.to_string() } else { format!("{t} — {app}") });
    }

    pub(super) fn resize_from(&self, edge: Edge) {
        use tao::window::ResizeDirection as D;
        let dir = match edge {
            Edge::NorthWest => D::NorthWest,
            Edge::NorthEast => D::NorthEast,
            Edge::North => D::North,
        };
        let _ = self.w.window.drag_resize_window(dir);
    }
}
