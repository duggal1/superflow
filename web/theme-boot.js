// Classic script in <head>: picks the sky before first paint so Dark never flashes Light.
(() => {
  let choice = null;
  try {
    choice = localStorage.getItem('superflow.theme');
  } catch {}
  const dark =
    choice === 'dark' || (choice === 'system' && matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.sky = dark ? 'night' : 'day';
})();
