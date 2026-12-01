//! Anti-rastreo (complementa al bloqueador de adblock.rs):
//!
//! - Prevención de rastreo de WebView2 (la de Edge) en nivel Estricto: bloquea cookies y
//!   almacenamiento de rastreadores conocidos entre sitios, también con el bloqueador apagado.
//! - Global Privacy Control: cabecera `Sec-GPC: 1` en cada página/iframe y
//!   `navigator.globalPrivacyControl = true`. Es la señal legal de "no vendas ni compartas mis datos".
//! - Limpieza de parámetros de rastreo en las URLs (utm_*, fbclid, gclid…) antes de navegar.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::WebResourceRequestedEventHandler;
use windows::core::{Interface, w};

pub type Flag = Arc<AtomicBool>;

/// Se inyecta en cada página (solo si el anti-rastreo estaba activo al crear la pestaña).
pub const GPC_JS: &str = "try{Object.defineProperty(Navigator.prototype,'globalPrivacyControl',\
{get:()=>true,configurable:true,enumerable:true})}catch(_){}";

/// Nivel de prevención de rastreo del perfil de la vista (afecta a todas las pestañas del perfil).
pub fn set_level(webview: &ICoreWebView2, strict: bool) {
    let level = if strict {
        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
    } else {
        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
    };
    unsafe {
        if let Ok(p) = webview
            .cast::<ICoreWebView2_13>()
            .and_then(|w| w.Profile())
            .and_then(|p| p.cast::<ICoreWebView2Profile3>())
        {
            let _ = p.SetPreferredTrackingPreventionLevel(level);
        }
    }
}

/// Agrega `Sec-GPC: 1` a la carga de páginas e iframes mientras `on` esté activo.
/// Solo se filtran documentos: los recursos no pasan por aquí (no cuesta rendimiento).
pub fn hook_gpc(webview: &ICoreWebView2, on: Flag) {
    unsafe {
        if webview.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT).is_err() {
            return;
        }
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            if !on.load(Ordering::Relaxed) {
                return Ok(());
            }
            // Con el bloqueador activo este evento también llega por recursos: solo documentos.
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut ctx)?;
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                args.Request()?.Headers()?.SetHeader(w!("Sec-GPC"), w!("1"))?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = webview.add_WebResourceRequested(&handler, &mut token);
    }
}

/// Parámetros que solo sirven para rastrear el clic (no cambian el contenido de la página).
const TRACKING_PARAMS: &[&str] = &[
    "fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid",
    "igshid", "igsh", "li_fat_id", "mc_eid", "_hsenc", "_hsmi", "__hssc", "__hstc", "__hsfp",
    "hsctatracking", "mkt_tok", "oly_anon_id", "oly_enc_id", "vero_id", "vero_conv", "rb_clickid",
    "s_cid", "_openstat", "srsltid", "epik", "ga_source", "ga_medium", "ga_campaign", "ga_content",
    "ga_term", "spm", "scm", "trk", "trkcampaign", "sc_campaign", "sc_channel", "sc_content",
    "sc_medium", "sc_outcome", "sc_geo", "sc_country", "wt_mc", "wt.mc_id", "_ga", "_gl",
];

/// Parámetros de rastreo que solo se quitan en ciertos sitios (en otros pueden significar otra cosa).
const SITE_PARAMS: &[(&str, &[&str])] = &[
    ("youtube.com", &["si", "pp", "feature"]),
    ("youtu.be", &["si", "feature"]),
    ("spotify.com", &["si", "context"]),
    ("instagram.com", &["igshid", "igsh"]),
    ("x.com", &["s", "t"]),
    ("twitter.com", &["s", "t"]),
    ("linkedin.com", &["trackingid", "refid", "lipi", "trk", "trkinfo"]),
    ("amazon.com", &["pd_rd_r", "pd_rd_w", "pd_rd_wg", "pf_rd_p", "pf_rd_r", "pd_rd_i", "ref_"]),
];

fn tracking_param(key: &str, host: &str) -> bool {
    let k = key.to_ascii_lowercase();
    if k.starts_with("utm_") || TRACKING_PARAMS.contains(&k.as_str()) {
        return true;
    }
    SITE_PARAMS.iter().any(|(site, keys)| {
        (host == *site || host.ends_with(&format!(".{site}"))) && keys.contains(&k.as_str())
    })
}

/// La URL sin parámetros de rastreo, o None si no tenía ninguno (o no es http/https).
pub fn clean_url(raw: &str) -> Option<String> {
    let mut u = url::Url::parse(raw).ok()?;
    if !matches!(u.scheme(), "http" | "https") || u.query().is_none() {
        return None;
    }
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let pairs: Vec<(String, String)> = u.query_pairs().into_owned().collect();
    let keep: Vec<&(String, String)> = pairs.iter().filter(|(k, _)| !tracking_param(k, &host)).collect();
    if keep.len() == pairs.len() {
        return None;
    }
    if keep.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(keep.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }
    Some(u.to_string())
}

#[cfg(test)]
mod tests {
    use super::clean_url;

    #[test]
    fn limpia() {
        assert_eq!(clean_url("https://a.cl/x?utm_source=fb&id=3#top").as_deref(), Some("https://a.cl/x?id=3#top"));
        assert_eq!(clean_url("https://a.cl/x?fbclid=abc").as_deref(), Some("https://a.cl/x"));
        assert_eq!(clean_url("https://youtu.be/abc?si=xyz&t=10").as_deref(), Some("https://youtu.be/abc?t=10"));
        assert_eq!(clean_url("https://www.youtube.com/watch?v=1&si=2").as_deref(), Some("https://www.youtube.com/watch?v=1"));
        assert_eq!(clean_url("https://a.cl/x?si=1&id=3"), None); // "si" solo en sitios conocidos
        assert_eq!(clean_url("https://a.cl/x?id=3"), None);
        assert_eq!(clean_url("about:blank"), None);
    }
}
