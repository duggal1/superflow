// glass.js
/** A real lens: the rim bends the pixels behind it. Chromium only; .glass must look finished without it. */
export function lens(el, { bevel = 18, pull = 56, frost = 4 } = {}) {
  if (!navigator.userAgentData?.brands?.some((b) => b.brand === 'Chromium')) return () => {};
  if (matchMedia('(prefers-reduced-transparency: reduce)').matches) return () => {};
  const NS = 'http://www.w3.org/2000/svg',
    id = 'lens-' + Math.random().toString(36).slice(2);
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('aria-hidden', 'true');
  svg.style.cssText = 'position:absolute;width:0;height:0';
  document.body.append(svg);
  function build() {
    const w = Math.round(el.offsetWidth),
      h = Math.round(el.offsetHeight);
    if (!w || !h) return;
    const r = Math.min(parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0, w / 2, h / 2),
      edge = Math.min(bevel, r || bevel);
    const c = Object.assign(document.createElement('canvas'), { width: w, height: h }),
      ctx = c.getContext('2d'),
      img = ctx.createImageData(w, h);
    for (let y = 0, i = 0; y < h; y++)
      for (let x = 0; x < w; x++, i += 4) {
        const px = x + 0.5 - w / 2,
          py = y + 0.5 - h / 2,
          qx = Math.abs(px) - (w / 2 - r),
          qy = Math.abs(py) - (h / 2 - r);
        const ox = Math.max(qx, 0),
          oy = Math.max(qy, 0),
          len = Math.hypot(ox, oy),
          depth = r - len - Math.min(Math.max(qx, qy), 0);
        const m = Math.max(0, 1 - Math.max(0, depth) / edge) ** 2.2,
          nx = len ? ox / len : +(qx > qy),
          ny = len ? oy / len : +(qy >= qx);
        img.data[i] = 128 - Math.sign(px) * nx * m * 127;
        img.data[i + 1] = 128 - Math.sign(py) * ny * m * 127;
        img.data[i + 2] = 128;
        img.data[i + 3] = 255;
      }
    ctx.putImageData(img, 0, 0);
    svg.innerHTML = `<filter id="${id}" x="0" y="0" width="${w}" height="${h}" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB"><feImage href="${c.toDataURL()}" width="${w}" height="${h}" result="m"/><feDisplacementMap in="SourceGraphic" in2="m" scale="${pull}" xChannelSelector="R" yChannelSelector="G"/></filter>`;
    el.style.backdropFilter = `blur(${frost}px) url(#${id}) saturate(1.6)`;
  }
  const ro = new ResizeObserver(build);
  ro.observe(el);
  return () => {
    ro.disconnect();
    svg.remove();
    el.style.backdropFilter = '';
  };
}

/** The rim light leans toward the pointer. */
export function lightFollows(el) {
  const move = (e) => {
    const b = el.getBoundingClientRect();
    el.style.setProperty('--lx', e.clientX - b.left + 'px');
    el.style.setProperty('--ly', e.clientY - b.top + 'px');
  };
  el.addEventListener('pointermove', move);
  return () => el.removeEventListener('pointermove', move);
}

/** Frost the room: blur everything except the trigger. `room` holds the app and is position: relative. */
export function frostRoom(room, trigger) {
  const f = document.createElement('div');
  f.className = 'frost';
  const a = room.getBoundingClientRect(),
    b = trigger.getBoundingClientRect(),
    x = b.left - a.left,
    y = b.top - a.top,
    w = b.width,
    h = b.height;
  const r = Math.min(parseFloat(getComputedStyle(trigger).borderTopLeftRadius) || 0, w / 2, h / 2),
    arc = (dx, dy) => `a${r} ${r} 0 0 1 ${dx} ${dy}`;
  f.style.clipPath = `path(evenodd, "M0 0H${a.width}V${a.height}H0Z M${x + r} ${y}h${w - 2 * r}${arc(r, r)}v${h - 2 * r}${arc(-r, r)}h${-(w - 2 * r)}${arc(-r, -r)}v${-(h - 2 * r)}${arc(r, -r)}Z")`;
  room.append(f);
  f.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 220, easing: 'ease-out' });
  return {
    el: f,
    thaw: () =>
      f
        .animate([{ opacity: 1 }, { opacity: 0 }], { duration: 140, fill: 'forwards' })
        .finished.then(() => f.remove()),
  };
}
