//! Vistas de WebView2: opciones comunes y enganche de sus eventos.

use crate::messages::UserEvent;
use crate::trace;
use tao::event_loop::EventLoopProxy;
use wry::{MemoryUsageLevel, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

/// Opciones que deben ser iguales en todas las vistas del perfil (WebView2 rechaza crear una vista
/// con opciones de entorno distintas a las del resto).
pub(crate) struct ViewOpts {
    pub(crate) private: bool,
    /// Aceleración por hardware (configuración); se lee al arrancar.
    pub(crate) gpu: bool,
}

/// Lo que wry pone por defecto (al pasar argumentos propios se reemplaza, así que se repite) más dos
/// ahorros de memoria: sin caché atrás/adelante (la página anterior no queda congelada en RAM) y sin
/// el renderer vacío que Chromium deja listo de antemano. Todas las vistas usan los mismos argumentos:
/// WebView2 rechaza vistas de un mismo perfil con argumentos distintos.
pub(crate) const BROWSER_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,BackForwardCache,SpareRendererForSitePerProcess";

pub(crate) fn web_builder<'a>(ctx: &'a mut WebContext, opts: &ViewOpts) -> WebViewBuilder<'a> {
    let b = WebViewBuilder::new_with_web_context(ctx).with_incognito(opts.private);
    if opts.gpu {
        b.with_additional_browser_args(BROWSER_ARGS)
    } else {
        // Sin GPU: todo (incluido el video) lo dibuja y decodifica la CPU.
        b.with_additional_browser_args(&format!("{BROWSER_ARGS} --disable-gpu"))
    }
}

pub(crate) fn hook_got_focus(view: &WebView, f: impl Fn() + 'static) {
    let handler = webview2_com::FocusChangedEventHandler::create(Box::new(move |_, _| {
        f();
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        let _ = view.controller().add_GotFocus(&handler, &mut token);
    }
}

/// Avisa cada cambio de zoom de la vista (Ctrl+rueda, Ctrl+±, Ctrl+0 o `zoom()`).
pub(crate) fn hook_zoom(view: &WebView, proxy: EventLoopProxy<UserEvent>, tab: u64) {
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

pub(crate) fn hook_fullscreen(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, proxy: EventLoopProxy<UserEvent>, tab: u64) {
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
pub(crate) fn hook_process_failed(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, tab: u64) {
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

pub(crate) fn web_error_name(c: i32) -> &'static str {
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
pub(crate) fn raise(view: &WebView) {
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
pub(crate) fn hook_messages(webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, proxy: EventLoopProxy<UserEvent>, tab: u64) {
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
pub(crate) fn clear_browsing_data(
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
pub(crate) fn background_memory(view: &WebView, in_call: bool) {
    if in_call || playing_audio(view) {
        trace::log("segundo plano con audio/llamada: se deja en memoria normal");
        return;
    }
    let _ = view.set_memory_usage_level(MemoryUsageLevel::Low);
}

/// ¿La pestaña está reproduciendo audio? (no se suspende, igual que en Chrome)
pub(crate) fn playing_audio(view: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::{Interface, BOOL};
    let Ok(wv) = view.webview().cast::<ICoreWebView2_8>() else { return false };
    let mut b = BOOL(0);
    unsafe { wv.IsDocumentPlayingAudio(&mut b).is_ok() && b.as_bool() }
}

/// Recorta una vista hija con esquinas redondeadas (las ventanas hijas no reciben las esquinas de DWM).
pub(crate) fn round_view(view: &WebView, w: f64, h: f64, radius: f64) {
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
