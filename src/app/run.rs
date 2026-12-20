//! Arranque y bucle de eventos.

use super::*;

pub(crate) fn run() {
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
        dock_hint: None,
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
        bg_limit: guard::Bucket::new(BG_BURST, BG_PER_SEC),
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
                    let _ = app.proxy.send_event(UserEvent::Refocus(window_id));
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
