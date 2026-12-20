//! Mensajes de `content.js`. Comparte el mundo JS con la página: cualquiera puede venir de ella,
//! así que aquí nada es de confianza (los límites están en `App::on_content`).

use super::secret;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub(crate) enum PageMsg {
    /// El DOM está armado: ya se puede mostrar una pestaña que se recargaba.
    Painted,
    /// Foco (o clic, con `click`) en un campo de login.
    Field {
        r: Option<FieldRect>,
        #[serde(default)]
        click: bool,
    },
    /// Apareció un formulario de login.
    LoginForm { r: Option<FieldRect>, step: LoginStep },
    LoginSubmit {
        #[serde(default, deserialize_with = "secret")]
        u: Zeroizing<String>,
        #[serde(deserialize_with = "secret")]
        p: Zeroizing<String>,
    },
    /// Al pasar a segundo plano: scroll y minuto del video.
    State { y: Option<f64>, media: Option<f64> },
    InCall { on: bool },
    /// Navegación interna (pushState).
    UrlChanged {
        #[serde(default, deserialize_with = "loose_text")]
        title: String,
    },
    PageClick,
    OpenBg { url: String },
    FindResult { i: u64, n: u64 },
}

/// Posición de un campo en la página.
#[derive(Deserialize, Clone, Copy)]
pub(crate) struct FieldRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LoginStep {
    Password,
    #[serde(other)]
    User,
}

impl PageMsg {
    pub(crate) fn parse(body: &str) -> Option<Self> {
        serde_json::from_str(body).ok()
    }
}

/// Texto, o vacío si es otra cosa: en una página con `<img name="title">`, `document.title` es un elemento.
fn loose_text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        _ => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_los_datos() {
        assert!(matches!(PageMsg::parse(r#"{"t":"painted"}"#), Some(PageMsg::Painted)));
        assert!(matches!(PageMsg::parse(r#"{"t":"field","r":{"x":1,"y":2.5,"w":3,"h":4}}"#), Some(PageMsg::Field { r: Some(_), click: false })));
        assert!(matches!(PageMsg::parse(r#"{"t":"field","r":null,"click":true}"#), Some(PageMsg::Field { r: None, click: true })));
        assert!(matches!(PageMsg::parse(r#"{"t":"login-form","step":"password"}"#), Some(PageMsg::LoginForm { step: LoginStep::Password, .. })));
        assert!(matches!(PageMsg::parse(r#"{"t":"login-form","step":"user"}"#), Some(PageMsg::LoginForm { step: LoginStep::User, .. })));
        assert!(matches!(PageMsg::parse(r#"{"t":"state","y":10,"media":0}"#), Some(PageMsg::State { y: Some(_), media: Some(_) })));
    }

    #[test]
    fn titulo_que_no_es_texto() {
        let Some(PageMsg::UrlChanged { title }) = PageMsg::parse(r#"{"t":"url-changed","title":{}}"#) else { panic!() };
        assert_eq!(title, "");
    }

    #[test]
    fn una_pagina_no_puede_mandar_acciones_de_la_barra() {
        for m in [r#"{"t":"vault-list"}"#, r#"{"t":"fill","user":"a"}"#, r#"{"t":"settings-set","settings":{}}"#] {
            assert!(PageMsg::parse(m).is_none(), "{m}");
        }
    }
}
