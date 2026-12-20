//! Bloqueo de anuncios y rastreadores con el motor `adblock` de Brave (EasyList + EasyPrivacy).
//!
//! Cada petición de una pestaña pasa por WebResourceRequested; si la regla coincide se responde
//! 403 sin salir a la red. La página principal nunca se bloquea.
//!
//! (Se probó uBlock Origin Lite como extensión: WebView2 la carga y sus reglas coinciden, pero no
//! aplica declarativeNetRequest, así que los anuncios se descargaban igual.)
//!
//! Las listas se guardan en `<local>\adblock\` y se renuevan en segundo plano cada 4 días.
//! El motor se arma en otro hilo y llega serializado al hilo de la interfaz.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
use windows::core::{Interface, PWSTR, w};

pub type Shared = Rc<RefCell<Option<adblock::Engine>>>;

const LISTS: &[(&str, &str)] = &[
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
/// Excepciones propias: reglas de las listas que rompen sitios.
/// - `/generate_204`: sondeo de conexión de Google. EasyPrivacy lo bloquea (`/generate_204?$image`)
///   y Gmail, al no recibir el 204, cree que no hay internet: "Sin conexión" y la barra cargando sin fin.
const EXCEPTIONS: &str = "@@/generate_204";

const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);

fn dir(local: &Path) -> PathBuf {
    local.join("adblock")
}

pub fn installed(local: &Path) -> bool {
    LISTS.iter().all(|(f, _)| dir(local).join(f).exists())
}

/// ¿Alguna lista falta o tiene más de 4 días?
pub fn stale(local: &Path) -> bool {
    LISTS.iter().any(|(f, _)| {
        std::fs::metadata(dir(local).join(f))
            .and_then(|m| m.modified())
            .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() > MAX_AGE)
            .unwrap_or(true)
    })
}

/// Descarga las listas (sin bloquear la interfaz). `done` recibe el resultado.
pub fn download(local: &Path, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    let target = dir(local);
    std::thread::spawn(move || done(fetch(&target)));
}

fn fetch(target: &Path) -> Result<(), String> {
    std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
    for (file, url) in LISTS {
        let tmp = target.join(format!("{file}.tmp"));
        // PowerShell trae HTTPS de serie: no hace falta sumar un cliente HTTP al navegador.
        let script = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; \
            [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
            Invoke-WebRequest -UseBasicParsing -Headers @{'User-Agent'='Duckint'} $env:DUCKINT_URL -OutFile $env:DUCKINT_OUT";
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .env("DUCKINT_URL", url)
            .env("DUCKINT_OUT", &tmp)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("No se pudo ejecutar PowerShell: {e}"))?;
        let ok = out.status.success() && std::fs::metadata(&tmp).map(|m| m.len() > 10_000).unwrap_or(false);
        if !ok {
            let _ = std::fs::remove_file(&tmp);
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(format!("No se pudo descargar {file}: {}", msg.lines().next().unwrap_or("error")));
        }
        std::fs::rename(&tmp, target.join(file)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Arma el motor con las listas guardadas y lo devuelve serializado (para cruzar de hilo).
pub fn build(local: &Path) -> Result<Vec<u8>, String> {
    let mut set = adblock::lists::FilterSet::new(false);
    for (file, _) in LISTS {
        let text = std::fs::read_to_string(dir(local).join(file)).map_err(|e| format!("{file}: {e}"))?;
        set.add_filter_list(text, adblock::lists::ParseOptions::default());
    }
    set.add_filter_list(EXCEPTIONS.to_string(), adblock::lists::ParseOptions::default());
    Ok(adblock::Engine::new_with_filter_set(set).serialize())
}

pub fn deserialize(bytes: &[u8]) -> Option<adblock::Engine> {
    let mut e = adblock::Engine::default();
    e.deserialize(bytes).ok()?;
    Some(e)
}

fn kind(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match ctx {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
        _ => "other",
    }
}

/// Filtra las peticiones de una pestaña (también las de sus iframes) con el motor compartido.
pub fn hook(webview: &ICoreWebView2, engine: Shared) {
    unsafe {
        let added = match webview.cast::<ICoreWebView2_22>() {
            Ok(wv22) => wv22
                .AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    // Sin service workers: al interceptar el de Gmail, sus peticiones quedaban
                    // pendientes para siempre y la página no terminaba de cargar (F5 sí, Ctrl+Shift+R no).
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
                )
                .is_ok(),
            Err(_) => false,
        };
        if !added && webview.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL).is_err() {
            return;
        }
        let Ok(env) = webview.cast::<ICoreWebView2_2>().and_then(|w| w.Environment()) else { return };
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let (Some(wv), Some(args)) = (sender, args) else { return Ok(()) };
            crate::trace::CHECKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let guard = engine.borrow();
            let Some(eng) = guard.as_ref() else { return Ok(()) };
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut ctx)?;
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                return Ok(()); // páginas e iframes se dejan pasar; sus recursos sí se filtran
            }
            let mut p = PWSTR::null();
            args.Request()?.Uri(&mut p)?;
            let url = take_pwstr(p);
            let mut p = PWSTR::null();
            wv.Source(&mut p)?;
            let src = take_pwstr(p);
            let Ok(req) = adblock::request::Request::new(&url, &src, kind(ctx), "GET") else { return Ok(()) };
            if eng.check_network_request(&req).should_block() {
                crate::trace::BLOCKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::trace::log(&format!("BLOQUEADO [{}] {} (página {})", kind(ctx), url, src));
                let resp = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = webview.add_WebResourceRequested(&handler, &mut token);
    }
}

#[cfg(test)]
mod tests {
    use super::EXCEPTIONS;

    #[test]
    fn no_bloquea_sondeo_de_conexion() {
        let mut set = adblock::lists::FilterSet::new(false);
        set.add_filter_list("/generate_204?$image\n||doubleclick.net^".to_string(), Default::default());
        set.add_filter_list(EXCEPTIONS.to_string(), Default::default());
        let eng = adblock::Engine::new_with_filter_set(set);
        let check = |url: &str, kind: &str| {
            let req = adblock::request::Request::new(url, "https://mail.google.com/mail/u/0/", kind, "GET").unwrap();
            eng.check_network_request(&req).should_block()
        };
        assert!(!check("https://mail.google.com/generate_204?vAas0g", "image"));
        assert!(check("https://ad.doubleclick.net/x", "image")); // el resto sigue bloqueándose
    }
}
