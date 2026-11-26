//! Descargas con interfaz propia: se intercepta DownloadStarting de WebView2 (se oculta la
//! burbuja de Edge), se guarda en la carpeta Descargas y se informa progreso/estado al bucle principal.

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
    Started { id: u64, url: String, path: String, total: i64 },
    Progress { id: u64, received: i64, total: i64 },
    State { id: u64, state: &'static str, received: i64 },
}

/// Operaciones vivas (COM, solo hilo de UI) para pausar/reanudar/cancelar.
pub type Ops = Rc<RefCell<HashMap<u64, ICoreWebView2DownloadOperation>>>;

pub struct Hook {
    pub ops: Ops,
    pub counter: Rc<Cell<u64>>,
    pub dir: PathBuf,
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    let clean = if clean.trim().is_empty() { "descarga".to_string() } else { clean };
    let first = dir.join(&clean);
    if !first.exists() {
        return first;
    }
    let p = Path::new(&clean);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("descarga");
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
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
    let (ops, counter, dir) = (h.ops.clone(), h.counter.clone(), h.dir.clone());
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
            let _ = std::fs::create_dir_all(&dir);
            let path = unique_path(&dir, &name);
            args.SetResultFilePath(&HSTRING::from(path.as_os_str()))?;
            args.SetHandled(true)?; // sin la burbuja de descargas de Edge
            let mut total = 0i64;
            let _ = op.TotalBytesToReceive(&mut total);

            let id = counter.get();
            counter.set(id + 1);
            ops.borrow_mut().insert(id, op.clone());
            let _ = proxy.send_event(wrap(tab, DlEvent::Started { id, url, path: path.display().to_string(), total }));

            let p2 = proxy.clone();
            let mut tok = 0i64;
            op.add_BytesReceivedChanged(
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
            )?;
            let p3 = proxy.clone();
            op.add_StateChanged(
                &StateChangedEventHandler::create(Box::new(move |op, _| {
                    if let Some(op) = op {
                        let (state, received) = state_of(&op)?;
                        let _ = p3.send_event(wrap(tab, DlEvent::State { id, state, received }));
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
        }
        Ok(())
    }));
    let mut tok = 0i64;
    unsafe {
        let _ = wv4.add_DownloadStarting(&handler, &mut tok);
    }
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
