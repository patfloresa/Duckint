//! Reglas de seguridad entre las páginas web y el navegador.
//!
//! Las páginas comparten el mundo JS con content.js, así que todo lo que llega por
//! chrome.webview.postMessage puede venir de la página misma: se valida aquí y nada de lo
//! que mande una página termina ejecutando un programa en el equipo.

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, LaunchingExternalUriSchemeEventHandler};
use windows::core::{Interface, BOOL, PWSTR};

/// Tope de un mensaje de página (formularios, coordenadas: pocos cientos de bytes).
pub const MAX_PAGE_MSG: usize = 64 * 1024;

/// Una página solo puede pedir abrir pestañas web; nunca file:, data:, edge: ni protocolos de apps.
pub fn web_url(url: &str) -> bool {
    let l = url.trim_start().to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://")
}

/// ¿Puede la barra (o la burbuja) navegar a esta URL? Solo su propio HTML (NavigateToString).
/// Arrastrar un link o un .html sobre ellas cargaría una página con acceso al IPC del navegador.
pub fn chrome_nav_ok(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    l.starts_with("about:") || l.starts_with("data:text/html")
}

/// Protocolos que abren programas y se han usado para ejecutar código desde una página
/// (Follina ms-msdt, search-ms, ms-officecmd, instaladores…). Se bloquean siempre.
const BLOCKED_SCHEMES: &[&str] = &[
    "file", "ms-msdt", "search-ms", "search", "ms-search", "ms-officecmd", "ms-appinstaller",
    "ms-cxh", "ms-cxh-full", "ms-excel", "ms-word", "ms-powerpoint", "ms-access", "ms-visio",
    "ms-project", "ms-publisher", "ms-infopath", "ms-spd", "ms-officeapp", "ofe", "ofv", "ofc",
    "ms-settings", "ms-gamingoverlay", "ms-quick-assist", "ms-remoteassistance", "ms-windows-store",
    "ms-distributed-bearer", "shell", "mk", "its", "ms-its", "hcp", "vbscript", "javascript",
    "jar", "res", "ldap", "ssh", "telnet", "rlogin", "vscode", "vscode-insiders", "cursor",
    "steam", "wsl", "wt", "powershell", "cmd", "microsoft-edge", "msteams-insiders", "ms-rd",
];

pub fn scheme_of(uri: &str) -> String {
    uri.split(':').next().unwrap_or("").trim().to_ascii_lowercase()
}

pub fn blocked_scheme(uri: &str) -> bool {
    BLOCKED_SCHEMES.contains(&scheme_of(uri).as_str())
}

/// Archivos que al "Abrirlos" se ejecutan: para esos se muestra la carpeta en vez de lanzarlos.
const RUNNABLE: &[&str] = &[
    "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "psd1", "ps1xml", "vbs", "vbe", "js",
    "jse", "wsf", "wsh", "wsc", "hta", "msi", "msp", "mst", "msix", "msixbundle", "appx",
    "appxbundle", "appinstaller", "lnk", "url", "scf", "inf", "reg", "cpl", "msc", "jar", "dll",
    "sys", "application", "gadget", "settingcontent-ms", "library-ms", "search-ms", "diagcab",
    "chm", "iso", "img", "vhd", "vhdx", "xll", "xlam", "ppam", "docm", "xlsm", "pptm",
];

pub fn runnable_file(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e.trim_end_matches(['.', ' ']).to_ascii_lowercase());
    ext.is_some_and(|e| RUNNABLE.contains(&e.as_str()))
}

/// Lanzamiento de protocolos externos (mailto:, zoommtg:, ms-msdt:…) desde una pestaña:
/// bloquea los peligrosos y los que no vienen de un clic del usuario; el resto sigue con el
/// diálogo de confirmación de WebView2.
pub fn hook_external_schemes(webview: &ICoreWebView2) {
    let Ok(wv18) = webview.cast::<ICoreWebView2_18>() else { return };
    let handler = LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let mut p = PWSTR::null();
            args.Uri(&mut p)?;
            let uri = take_pwstr(p);
            let mut user = BOOL(0);
            let _ = args.IsUserInitiated(&mut user);
            if blocked_scheme(&uri) || !user.as_bool() {
                args.SetCancel(true)?;
            }
        }
        Ok(())
    }));
    let mut tok = Default::default();
    unsafe {
        let _ = wv18.add_LaunchingExternalUriScheme(&handler, &mut tok);
    }
}

/// Sin objetos host en las pestañas: ninguna página puede llamar código nativo por esa vía.
pub fn lock_settings(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(s) = webview.Settings() {
            let _ = s.SetAreHostObjectsAllowed(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(web_url("https://a.com/"));
        assert!(web_url("HTTP://a.com"));
        assert!(!web_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!web_url("data:text/html,<script>"));
        assert!(!web_url("javascript:alert(1)"));
        assert!(!web_url("ms-msdt:/id PCWDiagnostic"));
        assert!(chrome_nav_ok("about:blank"));
        assert!(chrome_nav_ok("data:text/html;charset=utf-8,..."));
        assert!(!chrome_nav_ok("https://evil.example/"));
        assert!(!chrome_nav_ok("file:///C:/x.html"));
    }

    #[test]
    fn schemes() {
        assert!(blocked_scheme("ms-msdt:/id PCWDiagnostic /skip force"));
        assert!(blocked_scheme("SEARCH-MS:query=x&crumb=location:\\\\evil\\share"));
        assert!(blocked_scheme("ms-officecmd:{...}"));
        assert!(!blocked_scheme("mailto:a@b.cl"));
        assert!(!blocked_scheme("zoommtg://zoom.us/join"));
    }

    #[test]
    fn runnable() {
        assert!(runnable_file(r"C:\Users\x\Downloads\setup.EXE"));
        assert!(runnable_file(r"C:\d\factura.pdf.bat"));
        assert!(runnable_file(r"C:\d\a.ps1 "));
        assert!(runnable_file(r"C:\d\acceso.lnk"));
        assert!(!runnable_file(r"C:\d\factura.pdf"));
        assert!(!runnable_file(r"C:\d\Debts.xlsx"));
        assert!(!runnable_file(r"C:\d\sin_extension"));
    }
}
