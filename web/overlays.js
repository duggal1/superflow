// One transient thumb for the currently scrolling surface.
const thumb = document.createElement('div');
thumb.className = 'scroll-grip';
thumb.ariaHidden = 'true';
thumb.hidden = true;
document.body.append(thumb);
let scroller, drag, hide;
function place(node) {
  if (!node?.isConnected || !node.clientHeight || node.scrollHeight <= node.clientHeight) return;
  scroller = node;
  const box = node.getBoundingClientRect();
  const h = Math.max(28, node.clientHeight ** 2 / node.scrollHeight);
  const travel = node.clientHeight - h;
  thumb.style.height = h + 'px';
  thumb.style.transform =
    'translate(' +
    (box.right - 15) +
    'px,' +
    (box.top + (travel * node.scrollTop) / (node.scrollHeight - node.clientHeight)) +
    'px)';
  thumb.hidden = false;
  clearTimeout(hide);
  hide = setTimeout(() => {
    if (!drag && !thumb.matches(':hover')) thumb.hidden = true;
  }, 900);
}
document.addEventListener(
  'scroll',
  (e) => {
    if (!drag || scroller === e.target) place(e.target);
  },
  true,
);
thumb.onpointerdown = (e) => {
  thumb.setPointerCapture(e.pointerId);
  drag = { y: e.clientY, top: scroller.scrollTop };
};
thumb.onpointermove = (e) => {
  if (drag)
    scroller.scrollTop =
      drag.top +
      ((e.clientY - drag.y) * (scroller.scrollHeight - scroller.clientHeight)) /
        Math.max(1, scroller.clientHeight - thumb.offsetHeight);
};
thumb.onlostpointercapture = () => {
  drag = null;
  place(scroller);
};
thumb.onpointerleave = () => place(scroller);
window.addEventListener('resize', () => (thumb.hidden = true));

let owner, timer;
const tip = document.createElement('div');
tip.id = 'row-tip';
tip.role = 'tooltip';
tip.className = 'glass glass-dense tooltip';
function close() {
  clearTimeout(timer);
  owner?.removeAttribute('aria-describedby');
  tip.remove();
  owner = null;
}
function offer(event) {
  const node = event.target.closest('.recent-row,.history-row,[data-tip]');
  if (!node || node === owner) return;
  close();
  const text = node.querySelector('.row-text');
  if (text && text.scrollWidth <= text.clientWidth) return;
  owner = node;
  timer = setTimeout(() => {
    if (!node.isConnected) return close();
    tip.textContent = text?.textContent || node.dataset.tip;
    const rect = node.getBoundingClientRect();
    document.body.append(tip);
    node.setAttribute('aria-describedby', tip.id);
    tip.style.left = Math.max(8, Math.min(innerWidth - tip.offsetWidth - 8, rect.left)) + 'px';
    tip.style.top = Math.max(8, Math.min(innerHeight - tip.offsetHeight - 8, rect.bottom + 6)) + 'px';
  }, 400);
}
for (const type of ['pointerover', 'focusin']) document.addEventListener(type, offer);
for (const type of ['pointerout', 'focusout'])
  document.addEventListener(type, (e) => {
    if (owner && !owner.contains(e.relatedTarget)) close();
  });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') close();
});
document.addEventListener('scroll', close, true);
document.addEventListener('pointerdown', close);
