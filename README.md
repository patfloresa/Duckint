<div align="center">

<img src="assets/logo.png" alt="Duckint, un pato abrazando el mundo" width="220">

# Duckint

**Un navegador liviano para Windows, hecho en Rust.**
Pocas pestañas pesando poco, contraseñas guardadas en serio y anuncios fuera.

[![Último release](https://img.shields.io/github/v/release/patfloresa/Duckint?display_name=release&label=versi%C3%B3n&color=f7a23b)](https://github.com/patfloresa/Duckint/releases/latest)
[![Compilación](https://img.shields.io/github/actions/workflow/status/patfloresa/Duckint/release.yml?branch=main&label=compilaci%C3%B3n)](https://github.com/patfloresa/Duckint/actions/workflows/release.yml)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-6a9cf2)
![Rust](https://img.shields.io/badge/hecho%20con-Rust-b7410e)
[![Licencia GPL-3.0](https://img.shields.io/badge/licencia-GPL--3.0-5fb85f)](LICENSE)

[**⬇ Descargar Duckint.exe**](https://github.com/patfloresa/Duckint/releases/latest/download/Duckint.exe)

</div>

---

## 🦆 Por qué Duckint

- **Liviano de verdad.** Todas las pestañas comparten un solo motor (WebView2, el de Edge que ya trae Windows). Las que no usas se duermen solas y despiertan donde las dejaste, con el scroll y el minuto del video.
- **Tus contraseñas, bajo llave.** Bóveda propia cifrada con Argon2id + AES-256-GCM + DPAPI. Solo rellena si el sitio coincide exactamente con el guardado.
- **Sin anuncios ni rastreo.** Bloqueador con el motor de Brave y las listas EasyList + EasyPrivacy, y limpieza de parámetros de rastreo en los enlaces.
- **Se actualiza solo.** Cada versión publicada va firmada; Duckint la baja en segundo plano, revisa la firma y basta con reiniciarlo.
- **Llegar y usar.** Importa marcadores, pestañas, historial y contraseñas desde Brave, Edge, Chrome, Vivaldi u Opera.

## 📥 Instalar

1. Descarga [`Duckint.exe`](https://github.com/patfloresa/Duckint/releases/latest/download/Duckint.exe).
2. Déjalo en `%LOCALAPPDATA%\Programs\Duckint\` y ábrelo. Desde esa carpeta se actualiza solo.
3. Para usarlo como navegador predeterminado: `⋮ → Configuración → Registrar Duckint como navegador`.

> Windows 11 ya trae WebView2. En Windows 10, si no lo tienes, se instala desde
> [la página de Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/).

## 🔄 Cómo se actualiza

```text
push a main ──► GitHub Actions compila ──► borrador build-<hora del commit> con Duckint.exe
tools\publicar.ps1 ──► lo firma en el PC del autor y lo publica
                                                  │
Duckint (al abrir y cada 6 h) ◄───────────────────┘
   └─ si el release es más nuevo: baja el exe, revisa la firma, lo cambia por el instalado y avisa
      ──► al reiniciar ya corre la versión nueva (y refresca su ícono en el menú Inicio)
```

Solo se actualiza la copia de `%LOCALAPPDATA%\Programs\Duckint`; un exe compilado a mano en `target\release` no se toca.

Para publicar, con los cambios en un commit: `.\tools\publicar.ps1` (pruebas, push, espera la compilación, firma y publica). La clave está solo en el almacén de
certificados del autor, no en GitHub. Copia de seguridad: `.\tools\firmar-release.ps1 -Respaldo <archivo.pfx>`; si se pierde la clave, las copias
instaladas no aceptan más actualizaciones.

## 🛠️ Compilar

Requiere Rust (toolchain MSVC) y Visual Studio Build Tools con la carga de trabajo C++.

```powershell
cargo build --release
.\target\release\Duckint.exe
```

Para instalar lo que compilaste (copia a `%LOCALAPPDATA%\Programs\Duckint`, lo registra como navegador
en HKCU y reapunta los accesos directos):

```powershell
.\tools\instalar.ps1            # -SinBuild para instalar el exe ya compilado
```

Para generar un instalador, `.\tools\empaquetar.ps1` genera `target\instalador\Duckint-<versión>-instalador.exe` (por usuario, sin
administrador; necesita Inno Setup 6 y signtool). Sin `-Huella` firma con un certificado autofirmado, así que SmartScreen avisa en otros PCs.

## 📋 Qué hace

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

Atajos: `Ctrl+T`, `Ctrl+W`, `Ctrl+Mayús+T` (reabrir la última pestaña cerrada), `Ctrl+L`, `Ctrl+F`, `Ctrl+H` (historial), `Ctrl+J` (descargas), `Ctrl+Mayús+N`, `Ctrl+Tab` / `Ctrl+Mayús+Tab` (pestaña siguiente / anterior), `Ctrl+1…8` (esa pestaña), `Ctrl+9` (la última), `F5`, `Alt+←/→`; clic medio en una pestaña la cierra. Ventana sin marco: se arrastra desde la zona de pestañas, doble clic maximiza. Las pestañas se reordenan arrastrándolas.

## ⚙️ Ajustes

Desde `⋮ → Configuración`: buscador, tema, color de acento, minutos de suspensión y de bloqueo, bloqueo de anuncios y registro como navegador (`settings.json`). Pendientes y próximos pasos en `PLAN.md`.

## 🔍 Diagnóstico (trace)

Para investigar lentitud o fallos: crea el archivo vacío `%LOCALAPPDATA%\Navegador\trace.on` y reinicia Duckint
(o lánzalo con la variable `DUCKINT_TRACE=<ruta del archivo>`). Queda registrando en `%LOCALAPPDATA%\Navegador\trace.txt`,
con fecha y hora: arranque, pestañas activadas/suspendidas y sus tiempos, clics en marcadores, cargas de página,
navegaciones fallidas (con el motivo), procesos de WebView2 caídos, descargas, recursos bloqueados, trabas del hilo de
la interfaz y cada ~5 min un resumen de pestañas, RAM libre y redibujos de la barra (veces y KB enviados). De los mensajes de la barra y las páginas solo se anota
el tipo, nunca el contenido. Pasados 20 MB, el anterior queda como `trace-viejo.txt`. Para apagarlo, borra `trace.on`.

## ⚠️ Límites conocidos

- Si olvidas la contraseña maestra, la bóveda no se recupera (borra `vault.bin` para empezar de nuevo).
- La memoria de una página pesada (Teams, Gmail) la decide la página; el ahorro viene de compartir el motor y suspender pestañas.
- Sin extensiones: WebView2 carga extensiones, pero no aplica `declarativeNetRequest` (probado con uBlock Origin Lite), por eso el bloqueo de anuncios es propio.
- En páginas `file://` no funcionan la burbuja de contraseñas ni el contador de coincidencias de `Ctrl+F`: Duckint descarta los mensajes de esas páginas.
- Los popups con tamaño (logins OAuth) se abren en ventana aparte de WebView2; el resto de `target=_blank` se abre en pestaña.

## 🤝 Colaborar y licencia

Duckint es software libre bajo la [GNU GPL v3](LICENSE) (o, a tu elección, cualquier versión posterior).
Puedes usarlo, estudiarlo, hacer un fork, modificarlo y compartirlo. Si repartes una versión modificada,
también tiene que ser libre: con su código publicado y bajo la misma licencia.

¿Una idea o un error? Abre un [issue](https://github.com/patfloresa/Duckint/issues) o manda un pull request: toda ayuda es bienvenida. 🦆
