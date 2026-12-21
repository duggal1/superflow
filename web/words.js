const lines = new WeakMap();
const ease = 'cubic-bezier(.22,1,.36,1)';
const soft = (y) => ({ opacity: 0, filter: 'blur(12px)', transform: 'translateY(' + y + 'em)' });
const sharp = { opacity: 1, filter: 'blur(0px)', transform: 'none' };
const motion = matchMedia('(prefers-reduced-motion:reduce)');
function animate(node, frames, duration, delay = 0) {
  const a = node.animate(frames, { duration, delay, easing: ease, fill: 'backwards' });
  return a.finished.catch(() => {});
}

// Match the editable tail in order, including unchanged words between corrections.
function matches(old, next) {
  const n = old.length,
    m = next.length;
  const lengths = Array.from({ length: n + 1 }, () => new Uint8Array(m + 1));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      lengths[i][j] =
        old[i].textContent.trimEnd() === next[j].trimEnd()
          ? 1 + lengths[i + 1][j + 1]
          : Math.max(lengths[i + 1][j], lengths[i][j + 1]);
  const keep = new Map();
  for (let i = 0, j = 0; i < n && j < m;) {
    if (old[i].textContent.trimEnd() === next[j].trimEnd()) keep.set(j++, old[i++]);
    else if (lengths[i + 1][j] >= lengths[i][j + 1]) i++;
    else j++;
  }
  return keep;
}
export function words(el, value) {
  let state = lines.get(el);
  if (!state) {
    state = { value: null, busy: false };
    lines.set(el, state);
  }
  if (state.value === value) return;
  state.value = value;
  if (!state.busy) void update(el, state);
}
async function update(el, state) {
  state.busy = true;
  const value = state.value;
  const tokens = value.match(/\S+\s*/gu) || [];
  const tail = tokens.slice(-40),
    prefix = tokens.slice(0, -40).join('');
  const old = [...el.children];
  const keep = matches(old, tail),
    retained = new Set(keep.values());
  const gone = old.filter((s) => !retained.has(s));
  const prefixCount = Math.max(0, tokens.length - 40);
  const settled = gone.splice(0, Math.max(0, prefixCount - (state.settled || 0)));
  state.settled = prefixCount;
  for (const s of settled) s.remove();
  const still = motion.matches;
  if (!still && gone.length && el.isConnected && el.offsetWidth) {
    await Promise.all(gone.map((s, i) => animate(s, [sharp, soft(-0.16)], 340, value ? 0 : i * 12)));
  }
  if (lines.get(el) !== state) return;
  const positions = new Map([...retained].map((s) => [s, [s.offsetLeft, s.offsetTop]]));
  let count = 0;
  const nodes = tail.map((t, i) => {
    if (keep.has(i)) {
      const span = keep.get(i);
      if (span.textContent !== t) span.textContent = t;
      return span;
    }
    const span = document.createElement('span');
    span.className = 'w';
    span.textContent = t;
    if (!still)
      animate(
        span,
        [soft(0.16), sharp],
        560,
        count++ * Math.min(55, 400 / Math.max(1, tail.length - keep.size)),
      );
    return span;
  });
  for (const s of gone) s.remove();
  if (el.firstChild?.nodeType === 3) el.firstChild.remove();
  if (prefix) el.prepend(prefix);
  let at = el.firstElementChild;
  for (const s of nodes) {
    if (at === s) at = at.nextElementSibling;
    else el.insertBefore(s, at);
  }
  if (!still)
    for (const [s, [x, y]] of positions) {
      const dx = x - s.offsetLeft,
        dy = y - s.offsetTop;
      if (dx || dy)
        animate(s, [{ transform: 'translate(' + dx + 'px,' + dy + 'px)' }, { transform: 'none' }], 420);
    }
  state.busy = false;
  if (state.value !== value) void update(el, state);
}

export function clearLine(el) {
  lines.delete(el);
  el.replaceChildren();
}
