const post = (m) => { try { window.chrome.webview.postMessage(JSON.stringify(m)); } catch (_) {} };
const visible = (el) => !!(el && (el.offsetWidth || el.offsetHeight || el.getClientRects().length));
const isUserInput = (i) => /^(text|email|tel|)$/.test((i.getAttribute('type') || '').toLowerCase());
const pwFields = () => [...document.querySelectorAll('input[type=password]')].filter(visible);

const userFieldFor = (pw) => {
  const scope = pw.form || document;
  const inputs = [...scope.querySelectorAll('input')].filter((i) => visible(i) && isUserInput(i));
  let before = null;
  for (const i of inputs) {
    if (i.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING) before = i;
  }
  return before || inputs.find((i) => /user|mail|login|rut|account/i.test(i.name + i.id + i.autocomplete)) || null;
};
