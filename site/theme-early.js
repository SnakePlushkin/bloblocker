// Set the theme before first paint; storage may be unavailable in private contexts.
(() => {
  let choice = 'system';
  try { choice = localStorage.getItem('blob-theme') || 'system'; } catch {}
  const dark = choice === 'dark' || (choice !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
})();
