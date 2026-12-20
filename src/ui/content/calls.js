// Llamadas (Meet, Teams, Zoom web…): con cámara/micrófono/pantalla compartida o una conexión
// WebRTC viva, avisa al navegador para que no suspenda la pestaña aunque esté de fondo y en
// silencio (IsDocumentPlayingAudio no basta: con nadie hablando da falso y se cortaba la llamada).
(() => {
  const tracks = new Set();
  const peers = new Set();
  let last = false;
  const report = () => {
    for (const t of tracks) if (t.readyState === 'ended') tracks.delete(t);
    for (const pc of peers) if (pc.connectionState === 'closed' || pc.signalingState === 'closed') peers.delete(pc);
    const on = tracks.size > 0 || peers.size > 0;
    if (on !== last) { last = on; post({ t: 'in-call', on }); }
  };
  const watchStream = (s) => {
    if (!s || !s.getTracks) return s;
    for (const t of s.getTracks()) {
      tracks.add(t);
      t.addEventListener('ended', report);
      const stop = t.stop;
      t.stop = function () { const r = stop.apply(this, arguments); tracks.delete(this); report(); return r; };
    }
    report();
    return s;
  };
  const md = navigator.mediaDevices;
  if (md) {
    for (const m of ['getUserMedia', 'getDisplayMedia']) {
      const orig = md[m];
      if (typeof orig === 'function') md[m] = function () { return orig.apply(this, arguments).then(watchStream); };
    }
  }
  const PC = window.RTCPeerConnection;
  if (typeof PC === 'function') {
    const Wrapped = function (...args) {
      const pc = new PC(...args);
      peers.add(pc);
      pc.addEventListener('connectionstatechange', report);
      pc.addEventListener('signalingstatechange', report);
      const close = pc.close;
      pc.close = function () { const r = close.apply(this, arguments); peers.delete(this); report(); return r; };
      report();
      return pc;
    };
    Wrapped.prototype = PC.prototype;
    Object.setPrototypeOf(Wrapped, PC);
    window.RTCPeerConnection = Wrapped;
    if (window.webkitRTCPeerConnection) window.webkitRTCPeerConnection = Wrapped;
  }
  setInterval(report, 15000); // pistas/conexiones que terminan sin evento
})();
