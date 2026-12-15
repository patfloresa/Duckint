//! Bóveda de contraseñas.
//!
//! Capas de protección del archivo `vault.bin`:
//! 1. Las credenciales se serializan y se cifran con AES-256-GCM.
//! 2. La llave AES se deriva de la contraseña maestra con Argon2id (64 MiB, 3 pasadas).
//! 3. El resultado se envuelve con DPAPI de Windows (ámbito usuario): copiado a otro
//!    PC u otro usuario de Windows, el archivo no se puede ni intentar descifrar.
//!
//! En memoria, la llave y las contraseñas se borran (zeroize) al bloquear o al soltarlas.

use aes_gcm::aead::{Aead, Generate, KeyInit, Nonce};
use aes_gcm::Aes256Gcm;
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize, Zeroizing};

const ARGON_M_KIB: u32 = 64 * 1024;
const ARGON_T: u32 = 3;
const ARGON_P: u32 = 1;
/// Largo permitido al crear una bóveda (las ya creadas se abren con la clave que tengan).
const MASTER_LEN: std::ops::RangeInclusive<usize> = 8..=16;
const DPAPI_ENTROPY: &[u8] = b"navegador-rust/vault/v1";

#[derive(Serialize, Deserialize, Clone)]
pub struct Credential {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub updated: u64,
}

impl Drop for Credential {
    fn drop(&mut self) {
        self.password.zeroize();
        self.username.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
struct VaultFile {
    v: u32,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    nonce: String,
    data: String,
}

pub struct Vault {
    path: PathBuf,
    key: Option<Zeroizing<[u8; 32]>>,
    salt: [u8; 16],
    params: (u32, u32, u32),
    entries: Vec<Credential>,
    last_used: Instant,
}

impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            key: None,
            salt: [0; 16],
            params: (ARGON_M_KIB, ARGON_T, ARGON_P),
            entries: Vec::new(),
            last_used: Instant::now(),
        }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn is_unlocked(&self) -> bool {
        self.key.is_some()
    }

    pub fn create(&mut self, master: &str) -> Result<(), String> {
        if self.exists() {
            return Err("La bóveda ya existe".into());
        }
        if !MASTER_LEN.contains(&master.chars().count()) {
            return Err(format!("La contraseña maestra debe tener entre {} y {} caracteres", MASTER_LEN.start(), MASTER_LEN.end()));
        }
        self.salt = <[u8; 16]>::generate();
        self.params = (ARGON_M_KIB, ARGON_T, ARGON_P);
        self.key = Some(derive_key(master, &self.salt, self.params)?);
        self.entries.clear();
        self.save()?;
        self.touch();
        Ok(())
    }

    pub fn unlock(&mut self, master: &str) -> Result<(), String> {
        let raw = std::fs::read(&self.path).map_err(|e| format!("No se pudo leer la bóveda: {e}"))?;
        let json = Zeroizing::new(dpapi(&raw, false).map_err(|_| {
            "La bóveda no se puede abrir con este usuario de Windows".to_string()
        })?);
        let file: VaultFile = serde_json::from_slice(&json).map_err(|_| "Bóveda dañada".to_string())?;
        let salt: [u8; 16] = B64
            .decode(&file.salt)
            .ok()
            .and_then(|s| s.try_into().ok())
            .ok_or("Bóveda dañada (salt)")?;
        let nonce_bytes = B64.decode(&file.nonce).map_err(|_| "Bóveda dañada (nonce)")?;
        let nonce = Nonce::<Aes256Gcm>::try_from(nonce_bytes.as_slice()).map_err(|_| "Bóveda dañada (nonce)")?;
        let data = B64.decode(&file.data).map_err(|_| "Bóveda dañada (datos)")?;
        let params = (file.m, file.t, file.p);
        let key = derive_key(master, &salt, params)?;
        let cipher = Aes256Gcm::new_from_slice(&key[..]).map_err(|e| e.to_string())?;
        let plain = Zeroizing::new(
            cipher
                .decrypt(&nonce, data.as_ref())
                .map_err(|_| "Contraseña maestra incorrecta".to_string())?,
        );
        let entries: Vec<Credential> = serde_json::from_slice(&plain).map_err(|_| "Bóveda dañada (json)")?;
        self.salt = salt;
        self.params = params;
        self.key = Some(key);
        self.entries = entries;
        self.touch();
        Ok(())
    }

    pub fn lock(&mut self) {
        self.key = None; // Zeroizing borra la llave al soltarla
        self.entries.clear(); // Credential::drop borra usuario y contraseña
    }

    pub fn touch(&mut self) {
        self.last_used = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        self.last_used.elapsed()
    }

    pub fn find(&self, origin: &str) -> Vec<&Credential> {
        self.entries.iter().filter(|c| c.origin == origin).collect()
    }

    pub fn list(&self) -> Vec<(String, String)> {
        let mut v: Vec<_> = self.entries.iter().map(|c| (c.origin.clone(), c.username.clone())).collect();
        v.sort();
        v
    }

    pub fn get(&self, origin: &str, username: &str) -> Option<&Credential> {
        self.entries.iter().find(|c| c.origin == origin && c.username == username)
    }

    pub fn upsert(&mut self, origin: &str, username: &str, password: &str) -> Result<(), String> {
        if !self.is_unlocked() {
            return Err("La bóveda está bloqueada".into());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if let Some(c) = self.entries.iter_mut().find(|c| c.origin == origin && c.username == username) {
            c.password.zeroize();
            c.password = password.to_string();
            c.updated = now;
        } else {
            self.entries.push(Credential {
                origin: origin.to_string(),
                username: username.to_string(),
                password: password.to_string(),
                updated: now,
            });
        }
        self.touch();
        self.save()
    }

    /// Agrega o actualiza varias credenciales y guarda una sola vez. Devuelve (nuevas, actualizadas).
    pub fn import<'a>(&mut self, items: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>) -> Result<(usize, usize), String> {
        if !self.is_unlocked() {
            return Err("La bóveda está bloqueada".into());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (mut added, mut updated) = (0, 0);
        for (origin, username, password) in items {
            if let Some(c) = self.entries.iter_mut().find(|c| c.origin == origin && c.username == username) {
                if c.password != password {
                    c.password.zeroize();
                    c.password = password.to_string();
                    c.updated = now;
                    updated += 1;
                }
            } else {
                self.entries.push(Credential {
                    origin: origin.to_string(),
                    username: username.to_string(),
                    password: password.to_string(),
                    updated: now,
                });
                added += 1;
            }
        }
        self.touch();
        if added + updated > 0 {
            self.save()?;
        }
        Ok((added, updated))
    }

    pub fn remove(&mut self, origin: &str, username: &str) -> Result<(), String> {
        if !self.is_unlocked() {
            return Err("La bóveda está bloqueada".into());
        }
        self.entries.retain(|c| !(c.origin == origin && c.username == username));
        self.touch();
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let key = self.key.as_ref().ok_or("La bóveda está bloqueada")?;
        let cipher = Aes256Gcm::new_from_slice(&key[..]).map_err(|e| e.to_string())?;
        let nonce = Nonce::<Aes256Gcm>::generate(); // nonce nuevo en cada guardado
        let plain = Zeroizing::new(serde_json::to_vec(&self.entries).map_err(|e| e.to_string())?);
        let data = cipher.encrypt(&nonce, plain.as_ref()).map_err(|_| "Error al cifrar")?;
        let file = VaultFile {
            v: 1,
            m: self.params.0,
            t: self.params.1,
            p: self.params.2,
            salt: B64.encode(self.salt),
            nonce: B64.encode(nonce.as_slice()),
            data: B64.encode(&data),
        };
        let json = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
        let wrapped = dpapi(&json, true)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // Escritura atómica: archivo temporal y luego reemplazo.
        let tmp = self.path.with_extension("bin.tmp");
        std::fs::write(&tmp, &wrapped).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn derive_key(master: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(master.as_bytes(), salt, &mut out[..])
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Cifra (`protect = true`) o descifra con DPAPI, ligado al usuario actual de Windows.
fn dpapi(data: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    dpapi_raw(data, protect, Some(DPAPI_ENTROPY))
}

/// Descifra un blob DPAPI de otra aplicación (p. ej. la llave de `Local State` de Brave).
pub fn dpapi_unprotect(data: &[u8], entropy: Option<&[u8]>) -> Result<Vec<u8>, String> {
    dpapi_raw(data, false, entropy)
}

fn dpapi_raw(data: &[u8], protect: bool, entropy: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let ent = entropy.map(|e| CRYPT_INTEGER_BLOB { cbData: e.len() as u32, pbData: e.as_ptr() as *mut u8 });
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let r = if protect {
            CryptProtectData(&input, windows::core::PCWSTR::null(), ent.as_ref().map(|e| e as *const _), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, ent.as_ref().map(|e| e as *const _), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        r.map_err(|e| format!("DPAPI: {e}"))?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crear_guardar_reabrir() {
        let dir = std::env::temp_dir().join(format!("navegador-test-{}", std::process::id()));
        let path = dir.join("vault.bin");
        let _ = std::fs::remove_file(&path);
        let mut v = Vault::new(path.clone());
        assert!(v.create("siete-7").is_err());
        assert!(v.create("diecisiete-letras").is_err());
        v.create("maestra-segura").unwrap();
        v.upsert("https://ejemplo.cl", "ana", "s3creta").unwrap();
        v.lock();
        assert!(!v.is_unlocked());
        assert!(v.unlock("incorrecta").is_err());
        v.unlock("maestra-segura").unwrap();
        assert_eq!(v.find("https://ejemplo.cl")[0].password, "s3creta");
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"s3creta"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
