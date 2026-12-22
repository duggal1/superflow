import { frostRoom } from './glass.js';
export function slider(label, max, disabled = false) {
  const input = document.createElement('span');
  input.setAttribute('role', 'slider');
  input.setAttribute('aria-label', label);
  input.setAttribute('aria-valuemin', '0');
  input.setAttribute('aria-valuemax', String(max));
  input.setAttribute('aria-disabled', String(disabled));
  input.tabIndex = disabled ? -1 : 0;
  Object.defineProperty(input, 'value', {
    get: () => input.getAttribute('aria-valuenow'),
    set: (v) =>
      input.setAttribute('aria-valuenow', String(Math.round(Math.min(max, Math.max(0, Number(v)))))),
  });
  input.value = 0;
  if (disabled) return input;
  function update(v) {
    input.value = v;
    input.dispatchEvent(new Event('input'));
  }
  function drag(e) {
    const r = input.getBoundingClientRect();
    update(((e.clientX - r.left) / r.width) * max);
  }
  input.onpointerdown = (e) => {
    input.setPointerCapture(e.pointerId);
    input.focus();
    drag(e);
  };
  input.onpointermove = (e) => {
    if (input.hasPointerCapture(e.pointerId)) drag(e);
  };
  input.onlostpointercapture = () => input.dispatchEvent(new Event('change'));
  input.onkeydown = (e) => {
    const v = Number(input.value),
      n = e.shiftKey ? 10 : 1;
    const next = { Home: 0, End: max, ArrowUp: v + n, ArrowRight: v + n, ArrowDown: v - n, ArrowLeft: v - n }[
      e.key
    ];
    if (next !== undefined) {
      e.preventDefault();
      update(next);
      input.dispatchEvent(new Event('change'));
    }
  };
  return input;
}
// Custom presentation, native keyboard/pointer semantics. No dependencies.
export function scrubber({ label, value, onInput, onCommit, disabled = false }) {
  const root = document.createElement('label');
  root.className = 'pixel-scrubber';
  const title = document.createElement('span');
  title.className = 'scrub-label';
  title.textContent = label;
  const control = document.createElement('span');
  control.className = 'pixel-scrub-control';
  const output = document.createElement('output');
  const track = document.createElement('span');
  track.className = 'pixel-track';
  const pixels = document.createElement('span');
  pixels.className = 'pixel-track-fill';
  pixels.setAttribute('aria-hidden', 'true');
  const input = slider(label, 100, disabled);
  const thumb = document.createElement('span');
  thumb.className = 'pixel-thumb';
  thumb.setAttribute('aria-hidden', 'true');
  const paint = (v) => {
    input.value = String(v);
    root.style.setProperty('--amount', String(Number(input.value) / 100));
    output.value = input.value + '%';
    input.setAttribute('aria-valuetext', output.value);
  };
  input.addEventListener('input', () => {
    paint(input.value);
    onInput(Number(input.value));
  });
  input.addEventListener('change', () => onCommit(Number(input.value), paint));
  track.append(pixels, thumb, input);
  control.append(track, output);
  root.append(title, control);
  paint(value);
  return { root, paint, input };
}
export function picker({ label, value, options, onChange, disabled = false }) {
  const root = document.createElement('div');
  root.className = 'custom-picker';
  const trigger = document.createElement('button');
  trigger.type = 'button';
  trigger.setAttribute('role', 'combobox');
  trigger.disabled = disabled;
  trigger.className = 'picker-trigger';
  trigger.setAttribute('aria-haspopup', 'listbox');
  trigger.setAttribute('aria-expanded', 'false');
  trigger.setAttribute('aria-label', label);
  const text = document.createElement('span'),
    chevron = document.createElement('span');
  chevron.className = 'picker-chevron';
  chevron.setAttribute('aria-hidden', 'true');
  trigger.append(text, chevron);
  root.append(trigger);
  let frost,
    current = value,
    menu = null,
    controller = null,
    observer = null;
  const sync = () => {
    text.textContent = options.find((o) => o.id === current)?.label || '';
    trigger.setAttribute('aria-label', label + ': ' + text.textContent);
  };
  sync();
  const close = (restore = false) => {
    frost?.thaw();
    frost = null;
    observer?.disconnect();
    observer = null;
    controller?.abort();
    controller = null;
    const leaving = menu;
    menu = null;
    if (leaving) {
      leaving.inert = true;
      if (matchMedia('(prefers-reduced-motion:reduce)').matches) leaving.remove();
      else
        leaving
          .animate([{ opacity: 1 }, { opacity: 0, transform: 'scale(.96)' }], {
            duration: 120,
            fill: 'forwards',
          })
          .finished.finally(() => leaving.remove());
    }
    trigger.removeAttribute('aria-controls');
    trigger.setAttribute('aria-expanded', 'false');
    if (restore && trigger.isConnected) trigger.focus();
  };
  const open = () => {
    if (menu || trigger.disabled || !trigger.isConnected || !options.length) return;
    controller = new AbortController();
    const { signal } = controller;
    menu = document.createElement('div');
    frost = frostRoom(document.body, trigger);
    menu.className = 'picker-menu glass glass-dense';
    menu.id = 'picker-' + crypto.randomUUID();
    trigger.setAttribute('aria-controls', menu.id);
    menu.setAttribute('role', 'listbox');
    menu.setAttribute('aria-label', label);
    const choices = options.map((o) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('role', 'option');
      b.setAttribute('aria-selected', String(o.id === current));
      b.tabIndex = -1;
      b.textContent = o.label;
      b.addEventListener('click', () => {
        current = o.id;
        sync();
        close(true);
        onChange(current);
      });
      menu.append(b);
      return b;
    });
    document.body.append(menu);
    trigger.setAttribute('aria-expanded', 'true');
    const rect = trigger.getBoundingClientRect();
    menu.style.width = Math.min(innerWidth - 16, Math.max(220, rect.width)) + 'px';
    const height = menu.offsetHeight;
    menu.style.left = Math.max(8, Math.min(rect.left, innerWidth - menu.offsetWidth - 8)) + 'px';
    menu.style.top =
      (rect.bottom + height + 8 <= innerHeight ? rect.bottom + 6 : Math.max(8, rect.top - height - 6)) + 'px';
    menu.style.transformOrigin = rect.bottom + height + 8 <= innerHeight ? 'top right' : 'bottom right';
    if (!matchMedia('(prefers-reduced-motion:reduce)').matches)
      menu.animate(
        [
          { opacity: 0, transform: 'scale(.96)' },
          { opacity: 1, transform: 'none' },
        ],
        { duration: 180, easing: 'ease-out' },
      );
    const selected = Math.max(
      0,
      options.findIndex((o) => o.id === current),
    );
    choices[selected].focus({ preventScroll: true });
    observer = new MutationObserver(() => {
      if (!trigger.isConnected || trigger.disabled) close();
    });
    observer.observe(document.body, { childList: true, subtree: true });
    observer.observe(trigger, { attributes: true, attributeFilter: ['disabled'] });
    document.addEventListener(
      'pointerdown',
      (e) => {
        if (!root.contains(e.target) && !menu?.contains(e.target)) close();
      },
      { signal },
    );
    document.addEventListener(
      'focusin',
      (e) => {
        if (!root.contains(e.target) && !menu?.contains(e.target)) close();
      },
      { signal },
    );
    document.addEventListener(
      'scroll',
      (e) => {
        if (!menu?.contains(e.target) && Math.abs(trigger.getBoundingClientRect().top - rect.top) > 8)
          close(true);
      },
      { capture: true, signal },
    );
    window.addEventListener('resize', () => close(), { signal });
    menu.addEventListener('keydown', (e) => {
      let i = choices.indexOf(document.activeElement);
      if (e.key === 'Escape') {
        e.preventDefault();
        close(true);
        return;
      }
      if (e.key === 'Tab') {
        close(true);
        return;
      }
      if (e.key === 'ArrowDown') i = (i + 1) % choices.length;
      else if (e.key === 'ArrowUp') i = (i + choices.length - 1) % choices.length;
      else if (e.key === 'Home') i = 0;
      else if (e.key === 'End') i = choices.length - 1;
      else if (e.key.length === 1) {
        i = options.findIndex((o) => o.label.toLowerCase().startsWith(e.key.toLowerCase()));
        if (i < 0) return;
      } else return;
      e.preventDefault();
      choices[i].focus();
    });
  };
  trigger.addEventListener('click', () => (menu ? close(true) : open()));
  trigger.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      open();
    } else if (e.key === 'Escape') close(true);
  });
  return root;
}
