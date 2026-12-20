// Color de acento: [claro, oscuro, nombre].
const ACCENTS = {
  blue: ['#2563eb', '#3b82f6', 'Azul'],
  green: ['#16a34a', '#22c55e', 'Verde'],
  purple: ['#7c3aed', '#a78bfa', 'Morado'],
  orange: ['#ea580c', '#fb923c', 'Naranja'],
  pink: ['#db2777', '#f472b6', 'Rosa'],
};
const darkMode = matchMedia('(prefers-color-scheme: dark)');
let accentName = 'blue';
function applyAccent(name) {
  accentName = ACCENTS[name] ? name : 'blue';
  const dark = darkMode.matches, color = ACCENTS[accentName][dark ? 1 : 0], css = document.documentElement.style;
  css.setProperty('--accent', color);
  css.setProperty('--sel', `color-mix(in srgb, ${color} ${dark ? 28 : 16}%, var(--bg))`);
}
darkMode.addEventListener('change', () => applyAccent(accentName));
