//! Importar desde otros navegadores.

use super::*;

impl App {
    /// Importa una categoría desde el navegador `from` (id de `import::SOURCES`). Devuelve el mensaje para mostrar.
    pub(super) fn import_from(&mut self, from: &str, kind: &str, master: &str) -> Result<String, String> {
        if kind == "passwords-csv" {
            return self.import_password_csv(from, master);
        }
        let browser = import::Browser::locate(from)?;
        let name = browser.source.name;
        match kind {
            "bookmarks" => {
                let mut added = 0;
                for b in browser.bookmarks()? {
                    if !self.bookmarks.iter().any(|x| x.url == b.url) {
                        self.bookmarks.push(b);
                        added += 1;
                    }
                }
                store::save(&self.paths.bookmarks, &self.bookmarks);
                let urls: Vec<String> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
                let icons = self.import_icons(&browser, &urls);
                Ok(format!("{added} marcadores nuevos, {icons} íconos"))
            }
            "tabs" => {
                let t = browser.tabs()?;
                let open: HashSet<String> = self.w.tabs.iter().map(|t| t.live_url()).collect();
                let mut added = 0;
                for st in t.tabs.iter().filter(|st| !open.contains(&st.url)) {
                    let id = self.alloc_id();
                    // Quedan suspendidas: no cargan hasta que se abren.
                    self.w.tabs.push(Tab::new(id, &st.url, &st.title, st.pinned));
                    added += 1;
                }
                // Si solo había una pestaña en blanco, se reemplaza.
                if added > 0 && self.w.tabs.len() > added && self.w.tabs[0].url == NEW_TAB && self.w.tabs.len() - added == 1 {
                    let id = self.w.tabs[0].id;
                    self.close_tab(id);
                }
                self.save_session();
                let urls: Vec<String> = self.w.tabs.iter().map(|t| t.url.clone()).collect();
                self.import_icons(&browser, &urls);
                let note = if t.stale { format!(" (de la sesión anterior: {name} está abierto)") } else { String::new() };
                Ok(format!("{added} pestañas abiertas{note}"))
            }
            "history" => {
                let items = browser.history(history::MAX_ITEMS)?;
                let n = self.history.import(items.into_iter().map(|h| history::Visit {
                    url: h.url,
                    title: h.title,
                    ts: h.ts,
                    count: h.count,
                }));
                self.history.flush();
                Ok(format!("{n} páginas nuevas en el historial"))
            }
            "passwords" => {
                let p = browser.passwords()?;
                if p.logins.is_empty() && p.locked > 0 {
                    return Err(format!(
                        "{name} protege sus {} contraseñas con cifrado propio (v20): usa «Contraseñas desde CSV»",
                        p.locked
                    ));
                }
                self.ensure_vault(master)?;
                let (added, updated) = self
                    .vault
                    .import(p.logins.iter().map(|l| (l.origin.as_str(), l.username.as_str(), l.password.as_str())))?;
                let mut msg = format!("{added} contraseñas nuevas, {updated} actualizadas");
                if p.locked > 0 {
                    msg.push_str(&format!(
                        ". {} están protegidas por {name} y no se pueden leer desde fuera: expórtalas desde \
                         {} (Exportar contraseñas) a Descargas y usa «Contraseñas desde CSV»",
                        p.locked, browser.source.passwords_page
                    ));
                }
                Ok(msg)
            }
            _ => Err("Opción de importación desconocida".into()),
        }
    }

    /// Trae del otro navegador los íconos que falten para estas URLs. Devuelve cuántos se agregaron.
    pub(super) fn import_icons(&mut self, browser: &import::Browser, urls: &[String]) -> usize {
        let hosts: HashSet<String> = urls.iter().filter(|u| !self.favicons.has(u)).filter_map(|u| favicons::key(u)).collect();
        if hosts.is_empty() {
            return 0;
        }
        let Ok(found) = browser.favicons(&hosts) else { return 0 };
        let n = found.iter().filter(|(h, png)| self.favicons.set(&format!("https://{h}/"), png)).count();
        self.favicons.flush();
        n
    }

    pub(super) fn import_password_csv(&mut self, from: &str, master: &str) -> Result<String, String> {
        let path = import::find_password_csv(&self.dl_hook.dir.borrow()).ok_or_else(|| {
            let page = import::SOURCES.iter().find(|s| s.id == from).map_or("el otro navegador", |s| s.passwords_page);
            format!("No hay un CSV de contraseñas en {}. Expórtalo desde {page}", self.dl_hook.dir.borrow().display())
        })?;
        self.ensure_vault(master)?;
        let logins = import::read_password_csv(&path)?;
        let (added, updated) = self
            .vault
            .import(logins.iter().map(|l| (l.origin.as_str(), l.username.as_str(), l.password.as_str())))?;
        drop(logins);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        import::shred(&path)?;
        Ok(format!("{added} contraseñas nuevas, {updated} actualizadas desde «{name}» (el CSV se borró)"))
    }

    /// Botón «Importar» del panel: una categoría o todas. Cada resultado se muestra al terminar.
    pub(super) fn import(&mut self, what: &str, from: &str, master: &str) {
        let one = [what];
        let kinds: &[&str] = if what == "all" { &["bookmarks", "tabs", "history", "passwords"] } else { &one };
        for k in kinds {
            let r = self.import_from(from, k, master);
            let payload = json!({ "kind": k, "ok": r.is_ok(), "msg": r.unwrap_or_else(|e| e) });
            self.ui_call(&format!("ui.importResult({payload})"));
        }
        self.render();
    }
}
