// Draw the page in the appearance chosen in this browser before it first
// paints, so a dark page does not flash light. The app takes over once it
// loads (src/features/appearance); the key and values are the same there.
(() => {
  let choice = null;
  try {
    choice = localStorage.getItem('gyre.appearance');
  } catch {
    // Storage can be off: follow the system.
  }
  const dark =
    choice === 'dark' ||
    (choice !== 'light' &&
      window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
})();
