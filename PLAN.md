# Plan — Navegador

Estado al 2026-11-25 y lo que queda por hacer.

## Hecho y probado

| Área | Qué hace |
|---|---|
| Motor y memoria | Una sola instancia de WebView2 para todas las pestañas. Las pestañas ocultas bajan su prioridad de memoria y se suspenden tras N minutos (configurable). Clic derecho fija una pestaña. No se suspenden las pestañas con descargas en curso. Si a Windows le quedan menos de 1,5 GB de RAM libre, las pestañas de fondo (no fijadas) se suspenden al minuto. `content.js` vigila atributos del DOM solo en páginas con login (medido: 0 ms de CPU al scrollear YouTube). |
| Suspensión sin perder el lugar | Toma la URL en vivo (incluye cambios internos tipo YouTube por `pushState`) y al volver restaura el scroll y el minuto del video. No suspende pestañas que están reproduciendo audio. |
| Bóveda | Argon2id → AES-256-GCM → DPAPI en `%APPDATA%\Navegador\vault.bin`, con bloqueo automático. Solo rellena si el origen actual coincide con el guardado. |
| Burbuja de login | Ofrece guardar al iniciar sesión, aparece sola en páginas de login (rellenar o desbloquear), 🔑 la abre a mano y × la descarta para ese sitio durante la sesión. |
| Historial | Una entrada por URL con última visita y número de visitas (`history.json`, máx. 5000). Panel con búsqueda y agrupado por día (Ctrl+H). Sugerencias en la barra de direcciones. |
| Descargas | Interfaz propia (sin la de Edge) que guarda en la carpeta Descargas. Muestra progreso, pausa, reanuda, cancela, abre el archivo o la carpeta y reintenta (Ctrl+J). |
| Configuración | Buscador (Google, DuckDuckGo, Bing, Brave o personalizado con `%s`), tema (Windows, claro u oscuro, también para las páginas), color de acento, minutos de suspensión y de bloqueo. |
| Ventana | Sin barra de título de Windows: se arrastra desde las pestañas, doble clic maximiza, botones propios, borde superior para redimensionar y esquinas redondeadas. |
| Sesión y marcadores | Restaura las pestañas al abrir. Barra de marcadores y panel para administrarlos. |
| Importar desde Brave | Menú ⋮ → Importar desde Brave: marcadores (`Bookmarks`), pestañas (último `Sessions/Session_*` SNSS; con Brave abierto usa la sesión anterior), historial (`History`, 5000 más recientes) y contraseñas. Las v10 se descifran con la llave DPAPI de `Local State`; las v20 (cifrado ligado a la app) solo vía CSV exportado de Brave, que se toma de Descargas y se sobrescribe y borra. Prueba real: `cargo test real_brave -- --ignored --nocapture` (solo conteos). |

## Pendiente (por prioridad)

1. **Probar a mano** el arrastre de la ventana, la redimensión por el borde superior y el maximizado con varias pantallas. Las pruebas automáticas fueron por CDP y no cubren el mouse real.
2. **Buscar en la página (Ctrl+F)** y **zoom (Ctrl + / Ctrl −)**.
3. **Abrir enlaces en segundo plano** con clic medio (reordenar pestañas arrastrándolas ya está hecho).
4. **"Nunca guardar para este sitio"** de forma persistente. Hoy × solo descarta durante la sesión.
5. **Ventana privada**: una vista con `with_incognito(true)`, sin historial ni sesión.
6. **Navegador predeterminado**: ícono (pato, `assets/duckint.ico`) y accesos directos ya hechos; falta la opción de navegador predeterminado (registro de `http/https`).
7. **Repositorio git** para el proyecto (hoy no está versionado).
8. **Medir el consumo real** con el uso diario (Teams, WhatsApp Web y Jira como pestañas fijadas) y comparar con Brave.
9. **Bloqueo de anuncios** (sin YouTube: el usuario tiene Premium). Plan: A) cargar uBlock Origin Lite desempaquetado con `with_browser_extensions_enabled` + `with_extensions_path` (wry 0.58 lo soporta; costo casi cero, verificar que WebView2 soporte bien declarativeNetRequest). B) si no funciona, crate `adblock` de Brave + `WebResourceRequested` + CSS cosmético.

## Decisión: motor

Se mantiene WebView2 (decidido el 2026-11-25).

Medición con una sola pestaña de YouTube en cada navegador: Brave ~1,5 GB, este navegador ~0,7 GB. La página de YouTube pesa parecido en ambos (395 frente a 304 MB); el ahorro está en el coordinador, la GPU y los servicios.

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

- Compilar: `cargo build --release`. Prueba de la bóveda: `cargo test`.
- Perfil de prueba aislado: `NAVEGADOR_HOME=<carpeta>` usa otra carpeta para el perfil, la sesión y la bóveda, sin tocar los datos normales. Para borrarlo usar `rm -rf`, porque la caché de YouTube genera rutas de más de 260 caracteres.
- Pruebas automatizadas: lanzar con `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333` y manejarlo por CDP. La barra es la página con `window.ui`; la burbuja, la que tiene `window.pop`.
