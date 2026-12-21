export const glyphs = Object.freeze({
  Dashboard: 'M2 3h12v10H2zM6 3v10',
  History: 'M2 8a6 6 0 1 0 1.8-4.3L2 5M2 2v3h3M8 5v3l2 1.5',
  Settings:
    'M2 5h3m3 0h6M2 11h6m3 0h3M5 5a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0M8 11a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0',
  microphone: 'M6 4a2 2 0 0 1 4 0v3a2 2 0 0 1-4 0zM3 7a5 5 0 0 0 10 0M8 12v2',
  accessibility: 'M7 3a1 1 0 1 0 2 0 1 1 0 1 0-2 0M2 6l6 1 6-1M8 7v2l-3 5m3-5 3 5',
  inputMonitoring: 'M2 4h12v8H2zM4 7h.2M7 7h.2M10 7h.2M6 10h4',
  hold: 'M2 6l3-3 3 3M5 3v7M2 13h12M11 7h3v3h-3z',
  handsFree: 'M2 7v2m3-5v8m3-10v12m3-10v8m3-5v2',
  mark: 'M2 4h12M2 8h7m-7 4h4m3-1 2 2 3-4',
  milestone: 'M5 2h6v4a3 3 0 0 1-6 0zM5 4H2q0 4 3 4m6-4h3q0 4-3 4M8 9v4m-3 1h6',
  attention: 'M8 2l6 11H2zM8 6v3m0 2v.1',
  complete: 'M2 8a6 6 0 1 0 12 0A6 6 0 1 0 2 8M5 8l2 2 4-4',
  minus: 'M3 8h10',
  close: 'M4 4l8 8m0-8-8 8',
  processing: 'M4 2h8L4 14h8z',
  search: 'M2 7a5 5 0 1 0 10 0A5 5 0 1 0 2 7m9 4 3 3',
  copy: 'M6 6h8v8H6zM3 10H2V2h8v1',
  play: 'M5 3l8 5-8 5z',
  pause: 'M5 3v10M11 3v10',
  stop: 'M4 4h8v8H4z',
  check: 'M3 8l3 3 7-7',
  chevron: 'M6 4l4 4-4 4',
  recover: 'M2 7a6 6 0 1 1 1 5M2 3v4h4',
  wave: 'M2 8h3l2-5 2 10 2-5h3',
});
export function pixelIcon(name) {
  const ns = 'http://www.w3.org/2000/svg',
    svg = document.createElementNS(ns, 'svg'),
    path = document.createElementNS(ns, 'path');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('aria-hidden', 'true');
  svg.dataset.glyph = name;
  svg.classList.add('pixel-icon');
  path.setAttribute('d', glyphs[name] || glyphs.wave);
  svg.append(path);
  return svg;
}
