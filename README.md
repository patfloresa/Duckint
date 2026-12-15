# Duckint

Navegador liviano en Rust (tao + wry) sobre WebView2, el motor web nativo de Windows.

## Compilar y ejecutar

Requiere Rust (toolchain MSVC) y Visual Studio Build Tools con la carga de trabajo C++.

```powershell
cargo build --release
.\target\release\Duckint.exe
```

Para instalarlo (compila, copia a `%LOCALAPPDATA%\Programs\Duckint`, lo registra como navegador
en HKCU y reapunta los accesos directos):

```powershell
.\tools\instalar.ps1            # -SinBuild para instalar el exe ya compilado
```

Después se elige como predeterminado en Configuración → Aplicaciones predeterminadas → Duckint.

Para compartirlo, `.\tools\empaquetar.ps1` genera `target\instalador\Duckint-<versión>-instalador.exe` (por usuario, sin
administrador; necesita Inno Setup 6 y signtool). Sin `-Huella` firma con un certificado autofirmado, así que SmartScreen avisa en otros PCs.

## Qué hace

| Función | Detalle |
|---|---|
| Un solo motor | Todas las pestañas comparten una instancia de WebView2 (perfil en `%LOCALAPPDATA%\Navegador\perfil`). |
| Ahorro de RAM | Pestaña oculta → memoria "baja". Tras 10 min sin usarla se destruye su renderer (queda en cursiva) y se recarga al abrirla. Clic derecho en la pestaña = **fijar** (nunca se suspende: úsalo con Teams/WhatsApp). |
| Bóveda de contraseñas | `%APPDATA%\Navegador\vault.bin`: Argon2id (64 MiB) → AES-256-GCM → DPAPI del usuario de Windows. Nunca en cookies ni storage de la página. Se bloquea sola tras 15 min sin uso. |
| Guardar / rellenar | Al enviar un login ofrece guardarlo («Nunca para este sitio» lo recuerda en `nosave.json`). 🔑 rellena solo si el origen actual de la pestaña coincide exactamente con el guardado. |
| Sesiones | Pestañas abiertas en `session.json` (se restauran al abrir; solo carga la activa). Los logins de los sitios persisten como cookies en el perfil. |
| Marcadores | ☆ en la barra, barra de marcadores y `⋮ → Marcadores` (`bookmarks.json`). |
| Buscar en la página | `Ctrl+F`: resalta todas las coincidencias, Enter / Mayús+Enter para moverse. |
| Zoom | `Ctrl+rueda`, `Ctrl + / −`, `Ctrl+0`. Se recuerda por sitio (`zoom.json`); el botón con el % lo restablece. |
| Pestañas de fondo | Clic medio o `Ctrl+clic` en un enlace la abre detrás de la actual, sin cambiar de pestaña. |
| Ventana privada | `Ctrl+Mayús+N` o `⋮`. Perfil InPrivate temporal: sin historial, sesión, cookies ni caché guardados. |
| Bloqueo de anuncios | `⋮ → Configuración`. Motor `adblock` de Brave con EasyList + EasyPrivacy (en `%LOCALAPPDATA%\Navegador\adblock`, se renuevan cada 4 días). |
| Navegador predeterminado | `⋮ → Configuración → Registrar Duckint como navegador`. Si ya hay un Duckint abierto, los enlaces llegan como pestañas nuevas a esa ventana. |

Atajos: `Ctrl+T`, `Ctrl+W`, `Ctrl+Mayús+T` (reabrir la última pestaña cerrada), `Ctrl+L`, `Ctrl+F`, `Ctrl+H` (historial), `Ctrl+J` (descargas), `Ctrl+Mayús+N`, `F5`, `Alt+←/→`; clic medio en una pestaña la cierra. Ventana sin marco: se arrastra desde la zona de pestañas, doble clic maximiza. Las pestañas se reordenan arrastrándolas.

## Ajustes

Desde `⋮ → Configuración`: buscador, tema, color de acento, minutos de suspensión y de bloqueo, bloqueo de anuncios y registro como navegador (`settings.json`). Pendientes y próximos pasos en `PLAN.md`.

## Diagnóstico (trace)

Para investigar lentitud o fallos: crea el archivo vacío `%LOCALAPPDATA%\Navegador\trace.on` y reinicia Duckint
(o lánzalo con la variable `DUCKINT_TRACE=<ruta del archivo>`). Queda registrando en `%LOCALAPPDATA%\Navegador\trace.txt`,
con fecha y hora: arranque, pestañas activadas/suspendidas y sus tiempos, clics en marcadores, cargas de página,
navegaciones fallidas (con el motivo), procesos de WebView2 caídos, descargas, recursos bloqueados, trabas del hilo de
la interfaz y cada ~5 min un resumen de pestañas y RAM libre. De los mensajes de la barra y las páginas solo se anota
el tipo, nunca el contenido. Pasados 20 MB, el anterior queda como `trace-viejo.txt`. Para apagarlo, borra `trace.on`.

## Límites conocidos

- Si olvidas la contraseña maestra, la bóveda no se recupera (borra `vault.bin` para empezar de nuevo).
- La memoria de una página pesada (Teams, Gmail) la decide la página; el ahorro viene de compartir el motor y suspender pestañas.
- Sin extensiones: WebView2 carga extensiones, pero no aplica `declarativeNetRequest` (probado con uBlock Origin Lite), por eso el bloqueo de anuncios es propio.
- En páginas `file://` no funcionan la burbuja de contraseñas, `Ctrl+F` ni los atajos: wry descarta los mensajes de esas páginas.
- Los popups con tamaño (logins OAuth) se abren en ventana aparte de WebView2; el resto de `target=_blank` se abre en pestaña.
