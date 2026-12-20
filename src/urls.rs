//! URLs: origen, limpieza, comparación y texto de la barra de direcciones.

pub(crate) fn origin_of(u: &str) -> String {
    url::Url::parse(u).map(|u| u.origin().ascii_serialization()).unwrap_or_else(|_| "null".into())
}

/// Parámetros de rastreo o temporales que algunos sitios agregan y quitan solos (YouTube pone
/// `themeRefresh=1` mientras carga): no hacen que la página sea otra.
pub(crate) fn noise_param(k: &str) -> bool {
    k.starts_with("utm_") || matches!(k, "themeRefresh" | "fbclid" | "gclid" | "msclkid" | "si" | "igshid" | "ref_src")
}

/// URL sin #fragmento ni parámetros de ruido: la que se guarda como marcador.
pub(crate) fn clean_url(u: &str) -> String {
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
pub(crate) fn bm_key(u: &str) -> String {
    let c = clean_url(u);
    let Ok(p) = url::Url::parse(&c) else { return c };
    let host = p.host_str().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
    let q = p.query().map(|q| format!("?{q}")).unwrap_or_default();
    let port = p.port().map(|n| format!(":{n}")).unwrap_or_default();
    format!("{}://{}{}{}{}", p.scheme(), host, port, p.path().trim_end_matches('/'), q)
}

/// Texto de la barra de direcciones → URL (o búsqueda con la plantilla del buscador, que lleva %s).
pub(crate) fn normalize(input: &str, search: &str) -> String {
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
