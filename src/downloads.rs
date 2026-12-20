//! Descargas con interfaz propia: se intercepta DownloadStarting de WebView2 (se oculta la
//! burbuja de Edge), se pregunta dónde guardar (diálogo "Guardar como" en la última carpeta
//! usada) y se informa progreso/estado al bucle principal.
//!
//! El diálogo no se abre dentro del evento de WebView2: se toma un deferral, se avisa al bucle
//! principal (`DlEvent::Ask`) y desde ahí `resolve` muestra el diálogo y completa el deferral.

use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    take_pwstr, BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::HWND;

#[derive(Serialize, Deserialize, Clone)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: String,
    pub name: String,
    pub received: i64,
    pub total: i64,
    /// progress | paused | done | failed | canceled
    pub state: String,
    pub started: u64,
}

pub enum DlEvent {
    /// Empezó una descarga: falta preguntar dónde guardarla (ver `resolve`).
    Ask { id: u64 },
    Started { id: u64, url: String, path: String, total: i64 },
    Progress { id: u64, received: i64, total: i64 },
    State { id: u64, state: &'static str, received: i64 },
}

/// Operaciones vivas (COM, solo hilo de UI) para pausar/reanudar/cancelar.
pub type Ops = Rc<RefCell<HashMap<u64, ICoreWebView2DownloadOperation>>>;

/// Descarga detenida (deferral) mientras se pregunta dónde guardarla.
pub struct Asking {
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    op: ICoreWebView2DownloadOperation,
    url: String,
    name: String,
}

pub struct Hook {
    pub ops: Ops,
    pub counter: Rc<Cell<u64>>,
    /// Última carpeta donde se guardó algo (el diálogo parte ahí).
    pub dir: Rc<RefCell<PathBuf>>,
    pub asking: Rc<RefCell<HashMap<u64, Asking>>>,
}

fn clean_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    if clean.trim().is_empty() { "descarga".to_string() } else { clean }
}

fn state_of(op: &ICoreWebView2DownloadOperation) -> windows::core::Result<(&'static str, i64)> {
    unsafe {
        let mut s = COREWEBVIEW2_DOWNLOAD_STATE::default();
        op.State(&mut s)?;
        let mut received = 0i64;
        op.BytesReceived(&mut received)?;
        let state = if s == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            "done"
        } else if s == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
            "progress"
        } else {
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
            op.InterruptReason(&mut reason)?;
            let mut can = BOOL(0);
            let _ = op.CanResume(&mut can);
            if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                "canceled"
            } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED || can.as_bool() {
                "paused"
            } else {
                "failed"
            }
        };
        Ok((state, received))
    }
}

/// Engancha las descargas de una vista web; `wrap` arma el evento para el bucle principal.
pub fn hook<T: 'static>(
    webview: &ICoreWebView2,
    h: &Hook,
    proxy: EventLoopProxy<T>,
    tab: u64,
    wrap: fn(u64, DlEvent) -> T,
) {
    let Ok(wv4) = webview.cast::<ICoreWebView2_4>() else { return };
    let (counter, asking) = (h.counter.clone(), h.asking.clone());
    let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let op = args.DownloadOperation()?;
            let mut p = PWSTR::null();
            op.Uri(&mut p)?;
            let url = take_pwstr(p);
            let mut p = PWSTR::null();
            args.ResultFilePath(&mut p)?;
            let suggested = take_pwstr(p);
            let name = Path::new(&suggested).file_name().and_then(|n| n.to_str()).unwrap_or("descarga").to_string();
            args.SetHandled(true)?; // sin la burbuja de descargas de Edge
            let deferral = args.GetDeferral()?;
            let id = counter.get();
            counter.set(id + 1);
            asking.borrow_mut().insert(id, Asking { args: args.clone(), deferral, op, url, name });
            let _ = proxy.send_event(wrap(tab, DlEvent::Ask { id }));
        }
        Ok(())
    }));
    let mut tok = 0i64;
    unsafe {
        let _ = wv4.add_DownloadStarting(&handler, &mut tok);
    }
}

/// Pregunta dónde guardar la descarga `id` y la deja seguir (o la cancela si se cierra el
/// diálogo). Devuelve la carpeta elegida, que pasa a ser la última usada.
pub fn resolve<T: 'static>(
    h: &Hook,
    id: u64,
    owner: HWND,
    proxy: EventLoopProxy<T>,
    tab: u64,
    wrap: fn(u64, DlEvent) -> T,
) -> Option<PathBuf> {
    let a = h.asking.borrow_mut().remove(&id)?;
    let start = h.dir.borrow().clone();
    let chosen = save_dialog(owner, &start, &clean_name(&a.name));
    unsafe {
        let ok = chosen.as_ref().is_some_and(|p| a.args.SetResultFilePath(&HSTRING::from(p.as_os_str())).is_ok());
        let Some(path) = chosen.filter(|_| ok) else {
            let _ = a.args.SetCancel(true);
            let _ = a.deferral.Complete();
            return None;
        };
        let op = a.op;
        let mut total = 0i64;
        let _ = op.TotalBytesToReceive(&mut total);
        h.ops.borrow_mut().insert(id, op.clone());
        let _ = proxy.send_event(wrap(tab, DlEvent::Started { id, url: a.url, path: path.display().to_string(), total }));

        let p2 = proxy.clone();
        let mut tok = 0i64;
        let _ = op.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op {
                    let (mut r, mut t) = (0i64, 0i64);
                    op.BytesReceived(&mut r)?;
                    let _ = op.TotalBytesToReceive(&mut t);
                    let _ = p2.send_event(wrap(tab, DlEvent::Progress { id, received: r, total: t }));
                }
                Ok(())
            })),
            &mut tok,
        );
        let p3 = proxy.clone();
        let _ = op.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op {
                    let (state, received) = state_of(&op)?;
                    let _ = p3.send_event(wrap(tab, DlEvent::State { id, state, received }));
                }
                Ok(())
            })),
            &mut tok,
        );
        let _ = a.deferral.Complete();
        let dir = path.parent().map(Path::to_path_buf)?;
        *h.dir.borrow_mut() = dir.clone();
        Some(dir)
    }
}

/// Diálogo "Guardar como" de Windows, partiendo en `dir` con el nombre sugerido.
fn save_dialog(owner: HWND, dir: &Path, name: &str) -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetTitle(&HSTRING::from("Guardar descarga"));
        let _ = d.SetFileName(&HSTRING::from(name));
        // Si el nombre trae extensión, se mantiene aunque el usuario la borre al renombrar.
        let ext = Path::new(name).extension().and_then(|e| e.to_str()).map(str::to_string);
        let (label, spec) = match &ext {
            Some(e) => (HSTRING::from(format!("Archivo .{e}")), HSTRING::from(format!("*.{e}"))),
            None => (HSTRING::new(), HSTRING::new()),
        };
        let (all_l, all_s) = (HSTRING::from("Todos los archivos"), HSTRING::from("*.*"));
        if let Some(e) = &ext {
            let types = [
                COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) },
                COMDLG_FILTERSPEC { pszName: PCWSTR(all_l.as_ptr()), pszSpec: PCWSTR(all_s.as_ptr()) },
            ];
            let _ = d.SetFileTypes(&types);
            let _ = d.SetDefaultExtension(&HSTRING::from(e.as_str()));
        }
        if dir.is_dir() {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                let _ = d.SetFolder(&item);
            }
        }
        d.Show(Some(owner)).ok()?; // error = el usuario canceló
        let item = d.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// Estado real de cada descarga viva: (id, estado, recibidos, total). Respaldo de los eventos
/// BytesReceivedChanged/StateChanged, que WebView2 a veces no entrega (p. ej. si la descarga
/// terminó mientras estaba abierto el diálogo "Guardar como") y la descarga quedaba "Descargando".
pub fn poll(ops: &Ops) -> Vec<(u64, &'static str, i64, i64)> {
    ops.borrow()
        .iter()
        .filter_map(|(&id, op)| {
            let (state, received) = state_of(op).ok()?;
            let mut total = 0i64;
            unsafe {
                let _ = op.TotalBytesToReceive(&mut total);
            }
            Some((id, state, received, total))
        })
        .collect()
}

pub fn control(ops: &Ops, id: u64, action: &str) {
    if let Some(op) = ops.borrow().get(&id) {
        unsafe {
            let _ = match action {
                "pause" => op.Pause(),
                "resume" => op.Resume(),
                "cancel" => op.Cancel(),
                _ => Ok(()),
            };
        }
    }
}

/// Abre el archivo con su programa predeterminado.
pub fn open_file(path: &str) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// Abre el Explorador con el archivo seleccionado.
pub fn show_in_folder(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn();
}
