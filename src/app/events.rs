//! Reparto de eventos: del navegador, del teclado, de las páginas y de la barra.

use super::*;

impl App {
    pub(super) fn handle(&mut self, ev: UserEvent) {
        if let UserEvent::PageLoad { tab, url, finished: true } = &ev {
            if url == NEW_TAB {
                self.show_start(*tab); // antes de elegir ventana: la pestaña de reserva no está en ninguna
            }
        }
        // Primero la ventana del evento: la de la barra que habló, la de la pestaña, o la enfocada.
        let found = match &ev {
            UserEvent::Ui { win, .. } | UserEvent::WinKey { win, .. } | UserEvent::Refocus(win) | UserEvent::BarFocus(win) => self.select_win(*win),
            UserEvent::Content { tab, .. }
            | UserEvent::Key { tab, .. }
            | UserEvent::PageLoad { tab, .. }
            | UserEvent::Title { tab, .. }
            | UserEvent::NavStart { tab }
            | UserEvent::CleanNav { tab, .. }
            | UserEvent::Zoom { tab, .. }
            | UserEvent::FullScreen { tab, .. }
            | UserEvent::Favicon { tab, .. }
            | UserEvent::PageFocus(tab)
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
                if !matches!(k, "suggest" | "pop-size" | "key-activity" | "tear-over") {
                    trace::log(&format!("barra: acción '{k}'"));
                }
                self.on_ui(body)
            }
            UserEvent::Key { tab, key } => {
                // Vale aunque no sea la activa: mientras carga otra pestaña, el foco sigue en la anterior.
                trace::log(&format!("atajo {key:?} (foco en id={tab}, activa id={})", self.active_id()));
                self.on_key(key);
            }
            UserEvent::WinKey { key, .. } => self.on_key(key),
            UserEvent::Refocus(_) => self.restore_focus(),
            UserEvent::BarFocus(_) => self.w.bar_focus = true,
            UserEvent::PageFocus(_) => self.w.bar_focus = false,
            UserEvent::Content { tab, src, body } => {
                let k = trace::kind_of(&body);
                if !matches!(k, "state" | "page-click" | "field") {
                    trace::log(&format!("página id={tab}: mensaje '{k}'"));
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
            // Pedido por la página (target=_blank / window.open): solo http(s). Con load_url el host
            // se saltaría el bloqueo de Chromium a file:, y una página podría abrir archivos locales.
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

    pub(super) fn on_key(&mut self, key: keys::Key) {
        use keys::Key;
        match key {
            Key::NewTab => self.new_tab(NEW_TAB),
            Key::CloseTab => self.close_tab(self.active_id()),
            Key::Reopen => self.reopen_closed(),
            Key::Address => self.focus_address(),
            Key::History => self.ui_call("ui.openPanel('history')"),
            Key::Downloads => self.toggle_downloads(),
            Key::Find => self.find_open(),
            Key::Private => open_private_window(),
            Key::NextTab | Key::PrevTab | Key::Tab(_) | Key::LastTab => {
                if let Some(i) = key.target(self.w.active, self.w.tabs.len()).filter(|&i| i != self.w.active) {
                    self.activate(i);
                }
            }
        }
    }

    pub(super) fn on_content(&mut self, tab: u64, src: String, body: String) {
        let body = Zeroizing::new(body);
        // content.js comparte el mundo JS con la página: el mensaje puede venir de ella.
        if body.len() > guard::MAX_PAGE_MSG {
            return;
        }
        let Some(msg) = PageMsg::parse(&body) else { return };
        if matches!(msg, PageMsg::Painted) {
            return self.reveal_now(tab); // la página recargada ya tiene contenido: se muestra
        }
        if !(guard::web_url(&src) || src == NEW_TAB) {
            return;
        }
        let is_active = tab == self.active_id();
        match msg {
            PageMsg::Painted => {}
            PageMsg::Field { r, click } => {
                self.remember_field(tab, r);
                if click && is_active {
                    self.field_clicked(tab, origin_of(&src));
                }
            }
            PageMsg::LoginForm { r, step } => {
                self.remember_field(tab, r);
                if is_active && step == LoginStep::Password {
                    self.fill_second_step(tab, &origin_of(&src));
                }
            }
            PageMsg::LoginSubmit { u, p } => self.offer_save(tab, origin_of(&src), u, p),
            PageMsg::State { y, media } => self.remember_position(tab, y, media),
            PageMsg::InCall { on } => {
                if let Some(i) = self.tab_idx(tab) {
                    self.w.tabs[i].in_call = on;
                }
            }
            PageMsg::UrlChanged { title } => self.inner_navigation(tab, src, &title),
            PageMsg::PageClick => {
                if is_active && matches!(self.w.popup.kind, Some(PopKind::Suggest | PopKind::Menu | PopKind::Downloads | PopKind::Bar)) {
                    self.hide_popup();
                }
            }
            PageMsg::OpenBg { url } => {
                // La página puede mandarlo sin clic real: solo la pestaña activa y con tope.
                if is_active && guard::web_url(&url) && self.bg_limit.take() {
                    self.open_background(tab, &url);
                }
            }
            PageMsg::FindResult { i, n } => {
                if is_active && self.popup_is(PopKind::Find) {
                    self.popup_call(&format!("pop.findCount({i}, {n})"));
                }
            }
        }
    }

    /// Qué hace cada mensaje de la barra y la burbuja. La lógica está en el archivo de cada parte.
    pub(super) fn on_ui(&mut self, body: String) {
        let body = Zeroizing::new(body);
        let Some(msg) = UiMsg::parse(&body) else {
            trace::log(&format!("barra: mensaje '{}' desconocido o incompleto", trace::kind_of(&body)));
            return;
        };
        match msg {
            UiMsg::Ready => {
                trace::log("barra lista (JS cargado, ya acepta clics)");
                self.render();
            }

            // --- navegación y pestañas ---
            UiMsg::Navigate { url } => self.navigate(&url),
            UiMsg::OpenUrl { url, new_tab } => self.open_url(&url, new_tab),
            UiMsg::Back => self.eval_active("history.back()"),
            UiMsg::Forward => self.eval_active("history.forward()"),
            UiMsg::Reload => self.reload(),
            UiMsg::NewTab => self.new_tab(NEW_TAB),
            UiMsg::ReopenTab => self.reopen_closed(),
            UiMsg::CloseTab { id } => self.close_tab(id),
            UiMsg::SelectTab { id } => self.select_tab(id),
            UiMsg::TearOver { x, y } => self.tear_over(x, y),
            UiMsg::TearTab { id, x, y } => self.ask_tear(id, x, y),
            UiMsg::DockTab { id, to } => self.dock_tab(id, to),
            UiMsg::MoveTab { id, to } => self.move_tab(id, to),
            UiMsg::PinTab { id } => self.pin_tab(id),
            UiMsg::Key { k } => {
                if k == "w" {
                    self.close_tab(self.active_id());
                }
            }

            // --- barra de direcciones ---
            UiMsg::Suggest { q, x, w } => self.suggest(&q, x.unwrap_or(110.0), w.unwrap_or(600.0)),
            UiMsg::SuggestSel { sel } => {
                if self.popup_is(PopKind::Suggest) {
                    self.popup_call(&format!("pop.select({sel})"));
                }
            }
            UiMsg::SuggestHide => {
                if self.popup_is(PopKind::Suggest) {
                    self.hide_popup();
                }
            }

            // --- burbuja y paneles ---
            UiMsg::PopSize { h } => self.popup_sized(h.unwrap_or(120.0)),
            UiMsg::PopClose => self.close_popup(),
            UiMsg::MenuToggle => self.toggle_menu(),
            UiMsg::ToolbarClick => {
                if matches!(self.w.popup.kind, Some(PopKind::Menu | PopKind::Downloads | PopKind::Bar)) {
                    self.hide_popup();
                }
            }
            UiMsg::Panel { open } => self.set_panel(open),
            UiMsg::OpenPanel { name } => self.open_panel(&name),

            // --- contraseñas ---
            UiMsg::KeyClick => self.key_click(),
            UiMsg::VaultAsk => self.login_popup(true),
            UiMsg::VaultCreate { pw, after } => {
                let r = self.vault.create(&pw);
                self.vault_opened(r, &after);
            }
            UiMsg::VaultUnlock { pw, after } => {
                let r = self.vault.unlock(&pw);
                self.vault_opened(r, &after);
            }
            UiMsg::VaultLock => self.lock_vault(),
            UiMsg::VaultList => self.send_vault_list(),
            UiMsg::VaultAdd { origin, user, pass } => self.add_login(origin, &user, &pass),
            UiMsg::VaultDelete { origin, user } => {
                let r = self.vault.remove(&origin, &user);
                self.result("delete", r);
            }
            UiMsg::VaultReveal { origin, user } => self.reveal_password(&origin, &user),
            UiMsg::Fill { user } => {
                self.fill(&user);
                self.hide_popup();
            }
            UiMsg::SaveLogin { accept, never, pw } => {
                if !accept && never {
                    self.never_save_pending();
                }
                self.save_login(accept, &pw);
            }
            UiMsg::NosaveRemove { origin } => self.allow_save(&origin),

            // --- página activa ---
            UiMsg::FindOpen => self.find_open(),
            UiMsg::Find { q, dir } => self.find(q, dir),
            UiMsg::ZoomReset => self.zoom_active(0),
            UiMsg::ZoomStep { d } => self.zoom_active(d),

            // --- marcadores y carpetas ---
            UiMsg::BmToggle => self.toggle_bookmark(),
            UiMsg::BmRemove { url } => self.remove_bookmark(&url),
            UiMsg::BmEdit { url, title, new_url, folder } => self.edit_bookmark(&url, &title, &new_url, folder),
            UiMsg::BmEditOpen { url, x } => self.bookmark_editor(&url, x),
            UiMsg::FolderOpen { name, x } => self.open_folder(name, x),
            UiMsg::FolderAsk { old, x } => self.folder_editor(&old, x),
            UiMsg::FolderSave { old, name } => self.save_folder(&old, &name),
            UiMsg::FolderDelete { name } => self.delete_folder(&name),

            // --- historial y datos ---
            UiMsg::HistoryQuery { q } => self.send_history(&q),
            UiMsg::HistoryRemove { url } => {
                self.history.remove(&url);
                self.history.flush();
            }
            UiMsg::HistoryClear => {
                self.clear_history();
                self.ui_call("ui.historyList([])");
            }
            UiMsg::ClearData(what) => self.clear_data(what),
            UiMsg::Import { what, from, pw } => self.import(&what, &from, &pw),

            // --- descargas ---
            UiMsg::DlPause { id } => downloads::control(&self.dl_hook.ops, id, "pause"),
            UiMsg::DlResume { id } => downloads::control(&self.dl_hook.ops, id, "resume"),
            UiMsg::DlCancel { id } => downloads::control(&self.dl_hook.ops, id, "cancel"),
            UiMsg::DlOpen { id } => self.show_download(id, true),
            UiMsg::DlFolder { id } => self.show_download(id, false),
            UiMsg::DlRemove { id } => self.remove_download(id),
            UiMsg::DlClear => self.clear_downloads(),
            UiMsg::DlDir => self.open_downloads_dir(),

            // --- ventana sin marco ---
            UiMsg::WinDrag => {
                let _ = self.w.window.drag_window();
            }
            UiMsg::WinMax => self.w.window.set_maximized(!self.w.window.is_maximized()),
            UiMsg::WinMin => self.w.window.set_minimized(true),
            UiMsg::WinClose => self.close_win(),
            UiMsg::WinResize { dir } => self.resize_from(dir),

            // --- programa ---
            UiMsg::Private => open_private_window(),
            UiMsg::DefaultBrowser => {
                let r = defaults::register();
                self.result("default", r);
            }
            UiMsg::SettingsSet { settings } => self.set_settings(settings),
        }
    }
}
