//! Registro como navegador en Windows (solo HKEY_CURRENT_USER, sin permisos de administrador).
//!
//! Windows 10/11 no dejan que un programa se ponga solo como predeterminado: se registran las
//! capacidades (http, https, .html) y se abre Configuración → Aplicaciones predeterminadas → Duckint.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

const APP: &str = "Duckint";
const URL_PROGID: &str = "DuckintURL";
const HTML_PROGID: &str = "DuckintHTML";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\Duckint";

fn set(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let key_h = HSTRING::from(key);
    let name_h = name.map(HSTRING::from);
    let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let err = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key_h.as_ptr()),
            name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null()),
            REG_SZ.0,
            Some(data.as_ptr() as *const _),
            (data.len() * 2) as u32,
        )
    };
    err.ok().map_err(|e| format!("No se pudo escribir en el registro ({key}): {e}"))
}

fn progid(id: &str, desc: &str, exe: &str) -> Result<(), String> {
    let base = format!(r"Software\Classes\{id}");
    set(&base, None, desc)?;
    set(&base, Some("FriendlyTypeName"), desc)?;
    set(&format!(r"{base}\Application"), Some("ApplicationName"), APP)?;
    set(&format!(r"{base}\Application"), Some("ApplicationIcon"), &format!("{exe},0"))?;
    set(&format!(r"{base}\DefaultIcon"), None, &format!("{exe},0"))?;
    set(&format!(r"{base}\shell\open\command"), None, &format!("\"{exe}\" \"%1\""))
}

/// Registra Duckint y abre la página de Windows para elegirlo como predeterminado.
pub fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.display().to_string();
    progid(URL_PROGID, "Duckint URL", &exe)?;
    progid(HTML_PROGID, "Documento HTML de Duckint", &exe)?;

    set(CLIENT, None, APP)?;
    set(&format!(r"{CLIENT}\DefaultIcon"), None, &format!("{exe},0"))?;
    set(&format!(r"{CLIENT}\shell\open\command"), None, &format!("\"{exe}\""))?;
    let caps = format!(r"{CLIENT}\Capabilities");
    set(&caps, Some("ApplicationName"), APP)?;
    set(&caps, Some("ApplicationIcon"), &format!("{exe},0"))?;
    set(&caps, Some("ApplicationDescription"), "Navegador liviano sobre WebView2")?;
    set(&format!(r"{caps}\StartMenu"), Some("StartMenuInternet"), APP)?;
    for scheme in ["http", "https"] {
        set(&format!(r"{caps}\URLAssociations"), Some(scheme), URL_PROGID)?;
    }
    for ext in [".htm", ".html", ".xhtml", ".svg"] {
        set(&format!(r"{caps}\FileAssociations"), Some(ext), HTML_PROGID)?;
    }
    set(r"Software\RegisteredApplications", Some(APP), &caps)?;

    let _ = std::process::Command::new("explorer").arg("ms-settings:defaultapps?registeredAppUser=Duckint").spawn();
    Ok(())
}

/// Argumento de la línea de comandos → URL para abrir (una ruta de archivo pasa a file:///).
pub fn arg_to_url(arg: &str) -> Option<String> {
    let a = arg.trim().trim_matches('"');
    if a.is_empty() || a.starts_with("--") {
        return None;
    }
    let lower = a.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file:") {
        return Some(a.to_string());
    }
    let p = std::path::Path::new(a);
    if p.is_absolute() && p.exists() {
        return url::Url::from_file_path(p).ok().map(|u| u.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_en_el_registro() {
        let key = r"Software\DuckintPrueba\Capabilities";
        set(key, Some("ApplicationName"), "Duckint ñ").unwrap();
        let out = std::process::Command::new("reg").args(["query", &format!(r"HKCU\{key}"), "/v", "ApplicationName"]).output().unwrap();
        let _ = std::process::Command::new("reg").args(["delete", r"HKCU\Software\DuckintPrueba", "/f"]).output();
        assert!(String::from_utf8_lossy(&out.stdout).contains("Duckint"));
    }

    #[test]
    fn argumentos() {
        assert_eq!(arg_to_url("https://a.cl/x").as_deref(), Some("https://a.cl/x"));
        assert_eq!(arg_to_url("--private"), None);
        assert_eq!(arg_to_url("no-existe.html"), None);
        let f = std::env::current_exe().unwrap();
        assert!(arg_to_url(&f.display().to_string()).unwrap().starts_with("file:///"));
    }
}
