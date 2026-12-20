//! Contraseñas: burbuja de login, rellenar, guardar y estado de la bóveda.

use super::*;

impl App {
    /// 🔑 o página de login detectada: ofrece rellenar, o desbloquear/crear la bóveda.
    pub(super) fn login_popup(&mut self, focus: bool) {
        let origin = origin_of(&self.current_url());
        let state = if !self.vault.exists() {
            json!({ "mode": "unlock", "create": true, "after": "fill", "origin": origin })
        } else if !self.vault.is_unlocked() {
            json!({ "mode": "unlock", "create": false, "after": "fill", "origin": origin })
        } else {
            json!({ "mode": "fill", "origin": origin, "creds": self.creds_for(&origin) })
        };
        let is_fill = state["mode"] == "fill";
        self.show_popup(PopKind::Fill, state, focus, None);
        if is_fill {
            self.w.popup.field = self.fields.get(&self.active_id()).copied();
        }
    }

    pub(super) fn creds_for(&self, origin: &str) -> Vec<String> {
        if !self.vault.is_unlocked() {
            return Vec::new();
        }
        self.vault.find(origin).iter().map(|c| c.username.clone()).collect()
    }

    pub(super) fn after_unlock(&mut self, after: &str) {
        match after {
            "passwords" => {
                self.hide_popup();
                self.ui_call("ui.openPanel('passwords')");
            }
            "fill" => {
                let creds = self.creds_for(&origin_of(&self.current_url()));
                if creds.len() == 1 {
                    self.fill(&creds[0]);
                    self.hide_popup();
                } else {
                    self.login_popup(false);
                }
            }
            _ => self.hide_popup(),
        }
    }

    pub(super) fn fill(&mut self, user: &str) {
        if !self.vault.is_unlocked() {
            return;
        }
        let Some(view) = self.w.tabs.get(self.w.active).and_then(|t| t.view.as_ref()) else { return };
        let Ok(url) = view.url() else { return };
        let origin = origin_of(&url);
        let cred = self.vault.get(&origin, user).or_else(|| self.vault.find(&origin).into_iter().next());
        let Some(c) = cred else { return };
        self.last_fill = Some((self.w.tabs[self.w.active].id, origin.clone(), c.username.clone()));
        // Solo se rellena si el origen ACTUAL de la pestaña coincide con el guardado.
        let js = Zeroizing::new(format!(
            "window.__navFill && window.__navFill({}, {})",
            *js_str(&c.username),
            *js_str(&c.password)
        ));
        let _ = view.evaluate_script(&js);
        let _ = view.focus();
        self.vault.touch();
    }

    pub(super) fn save_login(&mut self, accept: bool, master: &str) {
        if !accept {
            self.pending = None;
            self.hide_popup();
            return;
        }
        if !self.vault.is_unlocked() {
            let r = if self.vault.exists() { self.vault.unlock(master) } else { self.vault.create(master) };
            if r.is_err() {
                return self.pop_result(&r);
            }
        }
        let r = match self.pending.take() {
            Some(p) => self.vault.upsert(&p.origin, &p.username, &p.password),
            None => Ok(()),
        };
        self.render();
        if r.is_ok() {
            self.popup_call("pop.show({mode:'info', text:'Contraseña guardada en la bóveda cifrada.'})");
        } else {
            self.pop_result(&r);
        }
    }

    /// Desbloquea (o crea) la bóveda con la contraseña maestra escrita en el panel.
    pub(super) fn ensure_vault(&mut self, master: &str) -> Result<(), String> {
        if self.vault.is_unlocked() {
            return Ok(());
        }
        if master.is_empty() {
            return Err("Escribe la contraseña maestra de la bóveda".into());
        }
        if self.vault.exists() { self.vault.unlock(master) } else { self.vault.create(master) }
    }

    pub(super) fn send_vault_list(&mut self) {
        let items: Vec<Value> = self
            .vault
            .list()
            .into_iter()
            .map(|(origin, user)| json!({ "origin": origin, "user": user }))
            .collect();
        self.vault.touch();
        self.ui_call(&format!("ui.vaultList({})", Value::Array(items)));
    }

    pub(super) fn vault_state(&self) -> &'static str {
        if !self.vault.exists() {
            "none"
        } else if self.vault.is_unlocked() {
            "unlocked"
        } else {
            "locked"
        }
    }

    pub(super) fn key_click(&mut self) {
        if self.popup_is(PopKind::Fill) {
            self.hide_popup();
        } else {
            self.login_popup(true);
        }
    }

    /// Resultado de crear o desbloquear la bóveda desde la burbuja.
    pub(super) fn vault_opened(&mut self, r: Result<(), String>, after: &str) {
        self.render();
        if r.is_ok() {
            self.after_unlock(after);
        } else {
            self.pop_result(&r);
        }
    }

    pub(super) fn lock_vault(&mut self) {
        self.vault.lock();
        if self.popup_is(PopKind::Menu) {
            self.hide_popup();
        }
        self.render();
    }

    pub(super) fn add_login(&mut self, site: String, user: &str, pass: &str) {
        let origin = origin_of(&if site.contains("://") { site } else { format!("https://{site}") });
        let r = if origin == "null" || pass.is_empty() {
            Err("Indica el sitio y la contraseña".to_string())
        } else {
            self.vault.upsert(&origin, user, pass)
        };
        self.result("add", r);
    }

    pub(super) fn reveal_password(&mut self, origin: &str, user: &str) {
        if let Some(c) = self.vault.get(origin, user) {
            let js = Zeroizing::new(format!("ui.reveal({}, {}, {})", *js_str(origin), *js_str(user), *js_str(&c.password)));
            self.ui_call(&js);
        }
        self.vault.touch();
    }

    /// «Nunca para este sitio» en la burbuja de guardar.
    pub(super) fn never_save_pending(&mut self) {
        let Some(p) = &self.pending else { return };
        if !self.never_save.contains(&p.origin) {
            self.never_save.push(p.origin.clone());
            self.never_save.sort();
            store::save(&self.paths.nosave, &self.never_save);
        }
    }

    pub(super) fn allow_save(&mut self, origin: &str) {
        self.never_save.retain(|x| x != origin);
        store::save(&self.paths.nosave, &self.never_save);
        self.render();
    }

    pub(super) fn remember_field(&mut self, tab: u64, r: Option<FieldRect>) {
        if let Some(r) = r.filter(|r| r.w > 0.0) {
            self.fields.insert(tab, (r.x, r.y, r.w, r.h));
        }
    }

    /// Clic en el usuario o la contraseña: con la bóveda bloqueada pide la clave maestra; desbloqueada,
    /// ofrece rellenar si hay cuentas del sitio. Es un clic explícito, así que vale aunque se haya
    /// cerrado la burbuja antes en este sitio.
    pub(super) fn field_clicked(&mut self, tab: u64, origin: String) {
        if !self.vault.exists() {
            return;
        }
        if self.popup_is(PopKind::Fill) {
            self.w.popup.field = self.fields.get(&tab).copied();
            return self.place_popup();
        }
        if self.w.popup.kind.is_some() {
            return;
        }
        if !self.vault.is_unlocked() {
            // Aviso chico bajo el campo y SIN foco: se puede seguir escribiendo. La clave
            // maestra se pide solo al pulsar "Desbloquear". Con "Ahora no" no vuelve en el sitio.
            if !self.dismissed.contains(&origin) {
                let state = json!({ "mode": "locked", "origin": origin });
                self.show_popup(PopKind::Fill, state, false, None);
                self.w.popup.field = self.fields.get(&tab).copied();
            }
        } else if !self.creds_for(&origin).is_empty() {
            self.login_popup(false);
        }
    }

    /// La burbuja ya no sale sola al cargar: aparece al hacer clic en un campo. Solo queda el segundo
    /// paso de un login en dos pasos: completa la contraseña de la cuenta elegida.
    pub(super) fn fill_second_step(&mut self, tab: u64, origin: &str) {
        if !self.vault.is_unlocked() {
            return;
        }
        if let Some((t, o, u)) = self.last_fill.clone() {
            if t == tab && o == origin && self.vault.get(&o, &u).is_some() {
                self.fill(&u);
            }
        }
    }

    /// Se envió un formulario de login: ofrece guardar la cuenta.
    pub(super) fn offer_save(&mut self, tab: u64, origin: String, username: Zeroizing<String>, password: Zeroizing<String>) {
        if !(origin.starts_with("https://") || origin.starts_with("http://")) || password.is_empty() {
            return;
        }
        // «Nunca para este sitio» (persistente) o cerrada con × en esta sesión.
        if self.never_save.contains(&origin) || self.dismissed.contains(&origin) {
            return;
        }
        if self.vault.is_unlocked() && self.vault.get(&origin, &username).is_some_and(|c| c.password == *password) {
            return; // ya guardada tal cual
        }
        let state = json!({
            "mode": "save", "origin": origin, "user": username.as_str(), "vault": self.vault_state(),
        });
        self.pending = Some(Pending { tab, origin, username, password });
        self.show_popup(PopKind::Save, state, false, None);
    }
}
