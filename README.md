# Navegador

Navegador liviano en Rust (tao + wry) sobre WebView2, el motor web nativo de Windows.

## Compilar y ejecutar

```powershell
cargo build --release
.\target\release\navegador.exe
```

## Qué hace

| Función | Detalle |
|---|---|
| Un solo motor | Todas las pestañas comparten una instancia de WebView2 (perfil en `%LOCALAPPDATA%\Navegador\perfil`). |
| Ahorro de RAM | Pestaña oculta → memoria "baja". Tras 10 min sin usarla se destruye su renderer (queda en cursiva) y se recarga al abrirla. Clic derecho en la pestaña = **fijar** (nunca se suspende: úsalo con Teams/WhatsApp). |
| Bóveda de contraseñas | `%APPDATA%\Navegador\vault.bin`: Argon2id (64 MiB) → AES-256-GCM → DPAPI del usuario de Windows. Nunca en cookies ni storage de la página. Se bloquea sola tras 15 min sin uso. |
| Guardar / rellenar | Al enviar un login ofrece guardarlo. 🔑 rellena solo si el origen actual de la pestaña coincide exactamente con el guardado. |
| Sesiones | Pestañas abiertas en `session.json` (se restauran al abrir; solo carga la activa). Los logins de los sitios persisten como cookies en el perfil. |
| Marcadores | ☆ en la barra, barra de marcadores y `⋮ → Administrar marcadores` (`bookmarks.json`). |

Atajos: `Ctrl+T`, `Ctrl+W`, `Ctrl+L`, `Ctrl+H` (historial), `Ctrl+J` (descargas), `F5`, `Alt+←/→`, clic medio cierra pestaña. Ventana sin marco: se arrastra desde la zona de pestañas, doble clic maximiza.

## Ajustes

Desde `⋮ → Configuración`: buscador, tema, color de acento, minutos de suspensión y de bloqueo (`settings.json`). Pendientes y próximos pasos en `PLAN.md`.

## Límites conocidos

- Si olvidas la contraseña maestra, la bóveda no se recupera (borra `vault.bin` para empezar de nuevo).
- La memoria de una página pesada (Teams, Gmail) la decide la página; el ahorro viene de compartir el motor y suspender pestañas.
- Sin extensiones.
- Los popups con tamaño (logins OAuth) se abren en ventana aparte de WebView2; el resto de `target=_blank` se abre en pestaña.
