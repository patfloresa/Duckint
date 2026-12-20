//! Mensajes de la barra y la burbuja (`{"t": "close-tab", "id": 3}`): uno por acción, con sus datos.
//! Los que traen contraseñas las guardan en `Zeroizing`; por eso `UiMsg` no es `Debug`.

use super::secret;
use serde::Deserialize;
use serde_json::Value;
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub(crate) enum UiMsg {
    /// La barra cargó su JS.
    Ready,

    // --- navegación y pestañas ---
    Navigate { url: String },
    OpenUrl {
        url: String,
        #[serde(default, rename = "newTab")]
        new_tab: bool,
    },
    Back,
    Forward,
    Reload,
    NewTab,
    ReopenTab,
    CloseTab { id: u64 },
    SelectTab { id: u64 },
    /// Pestaña arrastrada fuera de la barra. Punto en píxeles físicos desde la esquina de la ventana:
    /// así vale también entre pantallas con distinta escala.
    TearOver { x: f64, y: f64 },
    /// …y soltada ahí.
    TearTab { id: u64, x: f64, y: f64 },
    /// La barra donde se soltó una pestaña de otra ventana dice en qué lugar queda.
    DockTab { id: u64, to: usize },
    MoveTab { id: u64, to: usize },
    PinTab { id: u64 },
    /// Atajo escrito con el foco en la barra.
    Key { k: String },

    // --- barra de direcciones ---
    Suggest { q: String, x: Option<f64>, w: Option<f64> },
    SuggestSel { sel: i64 },
    SuggestHide,

    // --- burbuja y paneles ---
    PopSize { h: Option<f64> },
    PopClose,
    MenuToggle,
    ToolbarClick,
    Panel { open: bool },
    OpenPanel { name: String },

    // --- contraseñas ---
    KeyClick,
    VaultAsk,
    VaultCreate {
        #[serde(deserialize_with = "secret")]
        pw: Zeroizing<String>,
        #[serde(default)]
        after: String,
    },
    VaultUnlock {
        #[serde(deserialize_with = "secret")]
        pw: Zeroizing<String>,
        #[serde(default)]
        after: String,
    },
    VaultLock,
    VaultList,
    VaultAdd {
        origin: String,
        #[serde(deserialize_with = "secret")]
        user: Zeroizing<String>,
        #[serde(deserialize_with = "secret")]
        pass: Zeroizing<String>,
    },
    VaultDelete { origin: String, user: String },
    VaultReveal { origin: String, user: String },
    Fill { user: String },
    SaveLogin {
        accept: bool,
        #[serde(default)]
        never: bool,
        /// Contraseña maestra, si la bóveda está bloqueada.
        #[serde(default, deserialize_with = "secret")]
        pw: Zeroizing<String>,
    },
    NosaveRemove { origin: String },

    // --- página activa ---
    FindOpen,
    Find { q: String, dir: i64 },
    ZoomReset,
    ZoomStep { d: i64 },

    // --- marcadores y carpetas ---
    BmToggle,
    BmRemove { url: String },
    BmEdit {
        url: String,
        title: String,
        #[serde(rename = "newUrl")]
        new_url: String,
        /// Sin carpeta (panel de marcadores): no cambia.
        folder: Option<String>,
    },
    /// Sin `x`: desde otra burbuja, en el mismo lugar. Igual en las carpetas.
    BmEditOpen { url: String, x: Option<f64> },
    FolderOpen { name: String, x: Option<f64> },
    /// Nueva carpeta, o renombrar `old`.
    FolderAsk {
        #[serde(default)]
        old: String,
        x: Option<f64>,
    },
    FolderSave { old: String, name: String },
    FolderDelete { name: String },

    // --- historial y datos ---
    HistoryQuery { q: String },
    HistoryRemove { url: String },
    HistoryClear,
    ClearData(ClearData),
    Import {
        what: String,
        from: String,
        #[serde(default, deserialize_with = "secret")]
        pw: Zeroizing<String>,
    },

    // --- descargas ---
    DlPause { id: u64 },
    DlResume { id: u64 },
    DlCancel { id: u64 },
    DlOpen { id: u64 },
    DlFolder { id: u64 },
    DlRemove { id: u64 },
    DlClear,
    DlDir,

    // --- ventana sin marco ---
    WinDrag,
    WinMax,
    WinMin,
    WinClose,
    WinResize { dir: Edge },

    // --- programa ---
    Private,
    DefaultBrowser,
    /// Sin convertir todavía: si algo no calza, el panel muestra el motivo.
    SettingsSet { settings: Value },
}

/// Qué borrar en «Borrar datos de navegación».
#[derive(Deserialize, Clone, Copy, Default)]
#[serde(default)]
pub(crate) struct ClearData {
    pub history: bool,
    pub cookies: bool,
    pub cache: bool,
    pub site: bool,
}

/// Borde desde el que se cambia el tamaño de la ventana (los demás los maneja Windows).
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
pub(crate) enum Edge {
    NorthWest,
    NorthEast,
    #[serde(other)]
    North,
}

impl UiMsg {
    /// `None` si no es un mensaje conocido o le faltan datos. El motivo no se registra: el error de
    /// serde puede citar el contenido, y ahí puede venir una contraseña.
    pub(crate) fn parse(body: &str) -> Option<Self> {
        serde_json::from_str(body).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_los_datos() {
        assert!(matches!(UiMsg::parse(r#"{"t":"close-tab","id":7}"#), Some(UiMsg::CloseTab { id: 7 })));
        assert!(matches!(UiMsg::parse(r#"{"t":"open-url","url":"u","newTab":true}"#), Some(UiMsg::OpenUrl { new_tab: true, .. })));
        assert!(matches!(UiMsg::parse(r#"{"t":"open-url","url":"u"}"#), Some(UiMsg::OpenUrl { new_tab: false, .. })));
        let Some(UiMsg::Suggest { x, w, .. }) = UiMsg::parse(r#"{"t":"suggest","q":"a","x":110,"w":600.5}"#) else { panic!() };
        assert_eq!((x, w), (Some(110.0), Some(600.5)));
        assert!(matches!(UiMsg::parse(r#"{"t":"pop-size","h":null}"#), Some(UiMsg::PopSize { h: None })));
        assert!(matches!(UiMsg::parse(r#"{"t":"folder-open","name":"f"}"#), Some(UiMsg::FolderOpen { x: None, .. })));
        assert!(matches!(UiMsg::parse(r#"{"t":"win-resize","dir":"NorthEast"}"#), Some(UiMsg::WinResize { dir: Edge::NorthEast })));
        assert!(matches!(UiMsg::parse(r#"{"t":"win-resize","dir":"otro"}"#), Some(UiMsg::WinResize { dir: Edge::North })));
    }

    #[test]
    fn lee_contrasenas() {
        // Con caracteres escapados: serde_json las arma en otro búfer.
        let Some(UiMsg::VaultUnlock { pw, after }) = UiMsg::parse(r#"{"t":"vault-unlock","pw":"a\"b\\ñ","after":"fill"}"#) else { panic!() };
        assert_eq!((pw.as_str(), after.as_str()), ("a\"b\\ñ", "fill"));
        let Some(UiMsg::SaveLogin { accept, never, pw }) = UiMsg::parse(r#"{"t":"save-login","accept":false,"never":true}"#) else { panic!() };
        assert!(!accept && never && pw.is_empty());
    }

    #[test]
    fn borrar_datos_solo_lo_marcado() {
        let Some(UiMsg::ClearData(d)) = UiMsg::parse(r#"{"t":"clear-data","history":false,"cache":true,"cookies":false}"#) else { panic!() };
        assert!(d.cache && !d.history && !d.cookies && !d.site);
    }

    #[test]
    fn rechaza_lo_invalido() {
        for m in ["", "[]", "{}", r#"{"t":"no-existe"}"#, r#"{"t":"close-tab"}"#, r#"{"t":"close-tab","id":"7"}"#, r#"{"t":"close-tab","id":-1}"#] {
            assert!(UiMsg::parse(m).is_none(), "{m}");
        }
    }
}
