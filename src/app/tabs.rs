//! Pestañas: crear, activar, cerrar, reabrir, navegar y suspender.

use super::*;

impl App {
    /// Lo que se recuerda de una pestaña que ya no existe (cerrada o en una ventana cerrada).
    pub(super) fn forget_tab(&mut self, id: u64) {
        self.adblock_hooked.remove(&id);
        self.fields.remove(&id);
        if self.pending.as_ref().is_some_and(|p| p.tab == id) {
            self.pending = None;
        }
    }

    /// Saca una pestaña de la ventana de trabajo sin destruir su vista. La ventana queda con otra
    /// pestaña activa (o sin pestañas: quien llama decide qué hacer con ella).
    pub(super) fn detach_tab(&mut self, id: u64) -> Option<Tab> {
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

    pub(super) fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub(super) fn tab_idx(&self, id: u64) -> Option<usize> {
        self.w.tabs.iter().position(|t| t.id == id)
    }

    pub(super) fn active_id(&self) -> u64 {
        self.w.tabs.get(self.w.active).map(|t| t.id).unwrap_or(0)
    }

    pub(super) fn active_view(&self) -> Option<&WebView> {
        self.w.tabs.get(self.w.active).and_then(|t| t.view.as_ref())
    }

    pub(super) fn current_url(&self) -> String {
        let Some(tab) = self.w.tabs.get(self.w.active) else { return String::new() };
        tab.view
            .as_ref()
            .and_then(|v| v.url().ok())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| tab.url.clone())
    }

    pub(super) fn build_view(&mut self, id: u64, url: &str) -> Option<WebView> {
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
        let p = self.proxy.clone();
        keys::hook(&view.controller(), false, move |key| {
            let _ = p.send_event(UserEvent::Key { tab: id, key });
        });
        let p = self.proxy.clone();
        hook_got_focus(&view, move || {
            let _ = p.send_event(UserEvent::PageFocus(id));
        });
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

    /// Clic medio / Ctrl+clic en un enlace: pestaña nueva detrás de la actual, cargando en segundo plano.
    pub(super) fn open_background(&mut self, opener: u64, url: &str) {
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
    pub(super) fn on_external(&mut self, urls: Vec<String>) {
        if self.w.window.is_minimized() {
            self.w.window.set_minimized(false);
        }
        self.w.window.set_focus();
        // Llegan de otros programas: solo http(s), como las pestañas pedidas por páginas.
        for u in urls.into_iter().filter(|u| guard::web_url(u)) {
            self.new_tab(&u);
        }
    }

    pub(super) fn activate(&mut self, idx: usize) {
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
        // La que se deja cuenta su tiempo sin uso desde ahora, también si sigue a la vista (hold).
        if let Some(i) = prev_id.and_then(|id| self.tab_idx(id)) {
            self.w.tabs[i].last_active = Instant::now();
        }
        let tab = &self.w.tabs[idx];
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
    pub(super) fn reveal_now(&mut self, tab: u64) {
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
    pub(super) fn new_tab(&mut self, url: &str) {
        self.new_tab_at(url, self.w.tabs.len());
    }

    /// Enlace que abre una página (target=_blank, window.open): junto a la pestaña que lo abrió.
    pub(super) fn new_tab_next(&mut self, url: &str) {
        self.new_tab_at(url, self.w.active + 1);
    }

    pub(super) fn new_tab_at(&mut self, url: &str, pos: usize) {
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
    pub(super) fn refocus_address(&mut self, tab: u64) {
        let Some(i) = self.tab_idx(tab) else { return };
        let t = &self.w.tabs[i];
        if i == self.w.active && !self.w.panel && t.url == NEW_TAB && t.live_url() == NEW_TAB {
            let _ = self.w.toolbar.focus();
            self.ui_call("ui.focusAddress(true)");
        }
    }

    /// Prepara (más tarde, para no competir con lo que se está mostrando) la vista de la próxima pestaña nueva.
    pub(super) fn schedule_spare(&self, after: Duration) {
        if self.spare.is_some() {
            return;
        }
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(after);
            let _ = p.send_event(UserEvent::MakeSpare);
        });
    }

    pub(super) fn make_spare(&mut self) {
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

    /// Pone el logo en una pestaña en blanco (o en la de reserva, que aparecerá ya con él).
    pub(super) fn show_start(&self, id: u64) {
        let view = match &self.spare {
            Some((spare, view)) if *spare == id => Some(view),
            _ => self.all_tabs().find(|t| t.id == id).and_then(|t| t.view.as_ref()),
        };
        if let Some(v) = view {
            let _ = v.evaluate_script(crate::ui::start_js());
        }
    }

    pub(super) fn close_tab(&mut self, id: u64) {
        let Some(idx) = self.tab_idx(id) else { return };
        // Cerrar la única pestaña de la única ventana cierra el navegador (como Ctrl+W en otros navegadores).
        if self.w.tabs.len() == 1 && self.others.is_empty() {
            self.quit = true;
            return;
        }
        let was_active = idx == self.w.active;
        if was_active && self.popup_is(PopKind::Find) {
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
            if self.popup_is(PopKind::Save) {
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
    pub(super) fn reopen_closed(&mut self) {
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

    pub(super) fn navigate(&mut self, input: &str) {
        let url = normalize(input, self.settings.search_template());
        if self.popup_is(PopKind::Suggest) {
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

    pub(super) fn focus_address(&self) {
        let _ = self.w.toolbar.focus();
        self.ui_call("ui.focusAddress()");
    }

    pub(super) fn eval_active(&self, js: &str) {
        if let Some(v) = self.active_view() {
            let _ = v.evaluate_script(js);
        }
    }

    /// Suspende (destruye la vista de) las pestañas de fondo de la ventana de trabajo sin uso hace `after`.
    pub(super) fn suspend_idle(&mut self, after: Duration, downloading: &HashSet<u64>) -> bool {
        let mut changed = false;
        let active = self.w.active;
        for (i, t) in self.w.tabs.iter_mut().enumerate() {
            // Con sonido o en llamada (Meet/Teams) está en uso: el plazo corre desde la última vez que se
            // la vio así. Un directo calla por momentos (cortes, anuncios) y no por eso se suspende.
            if i != active && (t.in_call || t.view.as_ref().is_some_and(playing_audio)) {
                t.last_active = Instant::now();
                continue;
            }
            let eligible = i != active
                && !t.pinned
                && t.view.is_some()
                && !downloading.contains(&t.id)
                && t.last_active.elapsed() >= after;
            if !eligible {
                continue;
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

    /// Abre un marcador o una página del historial.
    pub(super) fn open_url(&mut self, url: &str, new_tab: bool) {
        trace::log(&format!("CLIC EN MARCADOR/historial -> {url}"));
        if new_tab {
            self.new_tab(&normalize(url, self.settings.search_template()));
        } else {
            self.navigate(url);
        }
    }

    pub(super) fn reload(&mut self) {
        match self.active_view() {
            Some(view) => {
                let _ = view.reload();
            }
            None => self.activate(self.w.active),
        }
    }

    pub(super) fn select_tab(&mut self, id: u64) {
        if let Some(i) = self.tab_idx(id) {
            self.activate(i);
        }
    }

    pub(super) fn move_tab(&mut self, id: u64, to: usize) {
        let Some(from) = self.tab_idx(id) else { return };
        let to = to.min(self.w.tabs.len() - 1);
        if from != to {
            let active_id = self.active_id();
            let tab = self.w.tabs.remove(from);
            self.w.tabs.insert(to, tab);
            self.w.active = self.tab_idx(active_id).unwrap_or(0);
            self.save_session();
        }
        self.render();
    }

    pub(super) fn pin_tab(&mut self, id: u64) {
        if let Some(i) = self.tab_idx(id) {
            self.w.tabs[i].pinned = !self.w.tabs[i].pinned;
            self.render();
            self.save_session();
        }
    }

    /// Scroll y minuto del video, para volver al mismo punto si la pestaña se suspende.
    pub(super) fn remember_position(&mut self, tab: u64, y: Option<f64>, media: Option<f64>) {
        if let Some(i) = self.tab_idx(tab) {
            self.w.tabs[i].scroll_y = y.unwrap_or(0.0).max(0.0);
            self.w.tabs[i].media_t = media.unwrap_or(0.0).max(0.0);
        }
    }

    /// Navegación interna (pushState): YouTube, Gmail, Jira… cambian de página sin recargar.
    pub(super) fn inner_navigation(&mut self, tab: u64, url: String, title: &str) {
        let Some(i) = self.tab_idx(tab) else { return };
        if self.w.tabs[i].url != url && (url.starts_with("http://") || url.starts_with("https://")) {
            self.w.tabs[i].url = url.clone();
            self.record_visit(&url, title);
            self.save_session();
            if tab == self.active_id() {
                self.render();
            }
        }
    }
}
