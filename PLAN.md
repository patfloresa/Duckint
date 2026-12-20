# Plan — Duckint

Estado al 2026-11-26 y lo que queda por hacer.

## Hecho y probado

| Área | Qué hace |
|---|---|
| Motor y memoria | Una sola instancia de WebView2 para todas las pestañas. Las pestañas ocultas bajan su prioridad de memoria y se suspenden tras N minutos (configurable). Clic derecho fija una pestaña. No se suspenden las pestañas con descargas en curso. Si a Windows le quedan menos de 1,5 GB de RAM libre, las pestañas de fondo (no fijadas) se suspenden al minuto. `ui/content/` vigila atributos del DOM solo en páginas con login (medido: 0 ms de CPU al scrollear YouTube). |
| Suspensión sin perder el lugar | Toma la URL en vivo (incluye cambios internos tipo YouTube por `pushState`) y al volver restaura el scroll y el minuto del video. No suspende pestañas que están reproduciendo audio. |
| Bóveda | Argon2id → AES-256-GCM → DPAPI en `%APPDATA%\Navegador\vault.bin`, con bloqueo automático. Solo rellena si el origen actual coincide con el guardado. |
| Burbuja de login | Ofrece guardar al iniciar sesión; aparece al hacer clic en un campo de login (rellenar o desbloquear); 🔑 la abre a mano. × descarta guardar en ese sitio durante la sesión y «Nunca para este sitio» lo recuerda (`nosave.json`, se edita en el panel de contraseñas). |
| Historial | Una entrada por URL con última visita y número de visitas (`history.json`, máx. 5000). Panel con búsqueda y agrupado por día (Ctrl+H). Sugerencias en la barra de direcciones. |
| Descargas | Interfaz propia (sin la de Edge) que guarda en la carpeta Descargas. Muestra progreso, pausa, reanuda, cancela, abre el archivo o la carpeta y reintenta (Ctrl+J). |
| Configuración | Buscador (Google, DuckDuckGo, Bing, Brave o personalizado con `%s`), tema (Windows, claro u oscuro, también para las páginas), color de acento, minutos de suspensión y de bloqueo. |
| Ventana | Sin barra de título de Windows: se arrastra desde las pestañas, doble clic maximiza, botones propios, borde superior para redimensionar y esquinas redondeadas. |
| Sesión y marcadores | Restaura las pestañas al abrir. Barra de marcadores y panel para administrarlos. |
| Buscar en la página | Ctrl+F abre la burbuja de búsqueda. Resalta todas las coincidencias con la CSS Custom Highlight API (no toca el DOM), muestra «n de m», Enter / Mayús+Enter recorren y se limpia al cerrar o navegar. |
| Zoom | Ctrl+rueda, Ctrl+±, Ctrl+0 (nativos de WebView2, `with_hotkeys_zoom`) y desde la barra. Se recuerda por host en `zoom.json` y se aplica al entrar al sitio. Ojo: `ZoomFactorChanged` solo salta con cambios del usuario, no con `SetZoomFactor`. |
| Pestañas de fondo | Clic medio o Ctrl+clic en un enlace (`ui/content/links.js`) abre la pestaña detrás de la actual, cargando con memoria baja; varias seguidas quedan en orden. |
| Arrastrar pestañas | La pestaña sigue al cursor y las vecinas se corren animadas; al soltar se desliza a su hueco. |
| Ventana privada | `Duckint.exe --private` (Ctrl+Mayús+N): proceso aparte con perfil InPrivate en `%TEMP%\Duckint-privada-<pid>`, sin historial ni sesión; la carpeta se borra al abrir la siguiente ventana privada. Usa los marcadores, la configuración y la bóveda normales. |
| Navegador predeterminado | Registra en HKCU los ProgID `DuckintURL`/`DuckintHTML`, `StartMenuInternet\Duckint` y `RegisteredApplications`, y abre Configuración de Windows para elegirlo. Una sola instancia: la segunda ejecución entrega sus URLs a la abierta por 127.0.0.1 (puerto y token en `instance.txt`). |
| Bloqueo de anuncios | Motor `adblock` de Brave con EasyList + EasyPrivacy sobre `WebResourceRequested` (también iframes, vía `ICoreWebView2_22`). Nunca bloquea documentos. Listas en `%LOCALAPPDATA%\Navegador\adblock`, renovadas cada 4 días; el motor se arma en otro hilo. Probado: bloquea adsbygoogle, doubleclick y google-analytics. |
| Ventana y pestañas a mano | Arrastre de la ventana, redimensión por el borde superior y arrastre de pestañas probados con el mouse real (2026-11-26). |
| Importar desde otro navegador | Menú ⋮ → Importar desde otro navegador (Brave, Edge, Chrome, Vivaldi u Opera; se listan los instalados, tabla `SOURCES` en `import.rs`): marcadores (`Bookmarks`), pestañas (último `Sessions/Session_*` SNSS; con el navegador abierto usa la sesión anterior), historial (`History`, 5000 más recientes) y contraseñas. Las v10 se descifran con la llave DPAPI de `Local State`; las v20 (cifrado ligado a la app) solo vía CSV exportado, que se toma de Descargas y se sobrescribe y borra. Prueba real: `cargo test real_browsers -- --ignored --nocapture` (solo conteos). |
| Atajos nativos | `keys.rs`: `AcceleratorKeyPressed` del controlador en cada página (la página no los puede falsificar) y, en la barra y la burbuja, solo los de cambiar de pestaña. Incluye Ctrl+Tab, Ctrl+Mayús+Tab y Ctrl+1…9. Las pestañas de fondo que pide una página tienen tope (`guard::Bucket`: 15 de una vez y luego 1 por segundo). Al volver a la ventana con Alt+Tab, `restore_focus` devuelve el foco a la página o a la barra: Windows lo deja en el marco y ahí no llegan teclas. |
| Diagnóstico (trace) | `trace.rs`, se activa con `trace.on` o `DUCKINT_TRACE` (ver README). El resumen de cada ~5 min incluye cuántas veces se redibujó la barra y los KB enviados, para medir el costo de `render()`. |
| Releases firmados | Actions deja el release en borrador; `tools\firmar-release.ps1` lo firma (ECDSA P-256, sobre etiqueta + SHA-256 del exe) y lo publica. `update.rs` no instala nada sin firma válida. Las acciones del workflow van fijadas a un SHA. |

## Pendiente (por prioridad)

1. **Historial**: `history.json` (1,2 MB) se reescribe entero con `to_vec_pretty` en cada revisión de 30 s si hubo visitas. Guardarlo sin formato y con menos frecuencia.
2. **Importar desde Brave en otro hilo**: hoy congela la ventana mientras dura.
3. **Detalles**:
   - Limpiar las carpetas temporales de la ventana privada también al iniciar en modo normal.
   - No mandar todos los íconos en base64 en cada `render()`.
   - Validar que las listas del bloqueador tengan líneas con forma de filtro (además del mínimo de 10 KB).
   - `cargo clippy --fix`.
4. **Medir a lo largo del día** (opcional; la foto puntual ya está en «Decisión: motor») con Teams, WhatsApp Web y Jira fijadas, usando `tools\medir-memoria.ps1`. Medir también el costo del bloqueo de anuncios encendido y apagado: cada petición pasa por el proceso del navegador.
5. **Bloqueo cosmético** (ocultar los huecos de anuncios con los selectores CSS de EasyList: `url_cosmetic_resources` del motor + `ui/content/`).
6. **Páginas file://**: los atajos ya son nativos, pero `on_content` descarta los mensajes de esas páginas, así que no hay burbuja de contraseñas ni contador de coincidencias en Ctrl+F.

## Descartado

- **uBlock Origin Lite como extensión** (probado el 2026-11-26): WebView2 la instala, su service worker corre y `testMatchOutcome` confirma que la regla coincide, pero el motor no aplica `declarativeNetRequest` y el anuncio se descarga igual.

## Decisión: motor

Se mantiene WebView2 (decidido el 2026-11-25).

Medición con una sola pestaña de YouTube en cada navegador: Brave ~1,5 GB, este navegador ~0,7 GB. La página de YouTube pesa parecido en ambos (395 frente a 304 MB); el ahorro está en el coordinador, la GPU y los servicios.

Medición con uso real (2026-11-26, sesiones iniciadas, mismas pestañas en los dos: Gmail, LinkedIn, YouTube inicio y un Shorts reproduciéndose; bloqueo de anuncios apagado). Memoria privada de cada navegador con todos sus procesos:

| | Brave | Duckint |
|---|---|---|
| Total | 1616 MB | 883 MB (−45 %) |
| Pestañas (renderers) | 1171 MB | 666 MB |
| GPU | 223 MB | 126 MB |
| Proceso principal | 174 MB | 64 MB |
| Servicios | 48 MB | 27 MB |

En Brave LinkedIn estaba dormida y en Duckint cargada, así que la diferencia real es algo mayor.

- CEF no ahorra nada: es el mismo Chromium.
- Gecko no se puede embeber en Windows.
- WebKit en Windows es experimental.
- Ladybird está en pre-alfa.
- Servo es la única alternativa 100 % Rust, pero la compatibilidad con YouTube, Teams y los logins es parcial. Reevaluarlo más adelante descargando `servoshell` nightly y midiendo con los mismos sitios.

## Riesgos y límites conocidos

- Si se olvida la contraseña maestra, no hay recuperación.
- Una pestaña suspendida pierde lo escrito sin enviar.
- Los popups de login OAuth ("Iniciar sesión con Google") se abren en una ventana de WebView2 aparte.
- El historial y los marcadores se guardan en JSON sin cifrar. Solo las contraseñas están cifradas.

## Cómo probar

- Compilar: `cargo build --release` (requiere Rust MSVC y VS Build Tools con C++). Pruebas: `cargo test` (bóveda, marcadores, importación, registro, zoom, argumentos).
- Consumo de memoria: `powershell -ExecutionPolicy Bypass -File tools\medir-memoria.ps1` anota cada 5 min la memoria privada de Duckint y de Brave (cada uno con todos sus procesos hijos) en `Documentos\duckint-memoria.csv`. Con `-Resumen` muestra promedio, mínimo y máximo de cada uno.
- Perfil de prueba aislado: `NAVEGADOR_HOME=<carpeta>` usa otra carpeta para el perfil, la sesión y la bóveda, sin tocar los datos normales. Para borrarlo usar `rm -rf`, porque la caché de YouTube genera rutas de más de 260 caracteres.
- Pruebas automatizadas: lanzar con `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333` y manejarlo por CDP. La barra es la página con `window.ui`; la burbuja, la que tiene `window.pop`. Las páginas de prueba deben servirse por HTTP (en file:// no llega el IPC). La ventana privada necesita otro puerto de depuración.
