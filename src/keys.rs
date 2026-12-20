//! Atajos de teclado nativos (AcceleratorKeyPressed de WebView2).
//!
//! Llegan del teclado, no de la página: un script no los puede falsificar, y funcionan también
//! donde no llegan los mensajes de content.js (file://).

use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    NewTab,
    CloseTab,
    Reopen,
    Address,
    History,
    Downloads,
    Find,
    Private,
    NextTab,
    PrevTab,
    /// Ctrl+1…8: esa pestaña (desde 0).
    Tab(usize),
    /// Ctrl+9: la última, como en Chrome.
    LastTab,
}

impl Key {
    pub fn switches_tab(self) -> bool {
        matches!(self, Key::NextTab | Key::PrevTab | Key::Tab(_) | Key::LastTab)
    }

    /// Pestaña a la que lleva, con `active` de `n`. Nada si no existe.
    pub fn target(self, active: usize, n: usize) -> Option<usize> {
        if n == 0 {
            return None;
        }
        match self {
            Key::NextTab => Some((active + 1) % n),
            Key::PrevTab => Some((active + n - 1) % n),
            Key::Tab(i) => (i < n).then_some(i),
            Key::LastTab => Some(n - 1),
            _ => None,
        }
    }
}

/// Atajo para una tecla virtual. Con Alt nunca: AltGr llega como Ctrl+Alt y escribe símbolos (@, #…).
fn shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Key> {
    if !ctrl || alt {
        return None;
    }
    Some(match (vk, shift) {
        (0x09, false) => Key::NextTab,
        (0x09, true) => Key::PrevTab,
        (0x31..=0x38, false) => Key::Tab((vk - 0x31) as usize),
        (0x61..=0x68, false) => Key::Tab((vk - 0x61) as usize), // teclado numérico
        (0x39 | 0x69, false) => Key::LastTab,
        (0x54, false) => Key::NewTab,    // T
        (0x54, true) => Key::Reopen,
        (0x57, false) => Key::CloseTab,  // W
        (0x4C, false) => Key::Address,   // L
        (0x48, false) => Key::History,   // H
        (0x4A, false) => Key::Downloads, // J
        (0x46, false) => Key::Find,      // F
        (0x4E, true) => Key::Private,    // N
        _ => return None,
    })
}

/// Escucha los atajos de una vista. `only_tabs`: solo los de cambiar de pestaña (la barra y la
/// burbuja manejan el resto en su propio HTML).
pub fn hook(controller: &ICoreWebView2Controller, only_tabs: bool, emit: impl Fn(Key) + 'static) {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                return Ok(());
            }
            let mut vk = 0u32;
            args.VirtualKey(&mut vk)?;
            let down = |k: u16| GetKeyState(k as i32) < 0;
            let Some(key) = shortcut(vk, down(VK_CONTROL.0), down(VK_SHIFT.0), down(VK_MENU.0)) else { return Ok(()) };
            if only_tabs && !key.switches_tab() {
                return Ok(());
            }
            args.SetHandled(true)?;
            // Tecla mantenida: repite solo el cambio de pestaña (no abre ni cierra en ráfaga).
            let mut st = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
            args.PhysicalKeyStatus(&mut st)?;
            if !st.WasKeyDown.as_bool() || key.switches_tab() {
                emit(key);
            }
        }
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atajos() {
        assert_eq!(shortcut(0x54, true, false, false), Some(Key::NewTab));
        assert_eq!(shortcut(0x54, true, true, false), Some(Key::Reopen));
        assert_eq!(shortcut(0x54, false, false, false), None);
        assert_eq!(shortcut(0x4E, true, false, false), None);
        assert_eq!(shortcut(0x31, true, false, false), Some(Key::Tab(0)));
        assert_eq!(shortcut(0x39, true, false, false), Some(Key::LastTab));
        assert_eq!(shortcut(0x30, true, false, false), None); // Ctrl+0 es del zoom
        assert_eq!(shortcut(0x32, true, false, true), None); // AltGr+2 escribe @
    }

    #[test]
    fn destino() {
        assert_eq!(Key::NextTab.target(2, 3), Some(0));
        assert_eq!(Key::PrevTab.target(0, 3), Some(2));
        assert_eq!(Key::Tab(4).target(0, 3), None);
        assert_eq!(Key::LastTab.target(0, 3), Some(2));
        assert_eq!(Key::NextTab.target(0, 0), None);
    }
}
