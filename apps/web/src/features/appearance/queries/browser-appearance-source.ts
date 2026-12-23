import type { AppearanceSource } from '../context/appearance-context';
import { parseAppearance } from '../core/appearance';

/**
 * Where this browser keeps the choice. `public/theme.js` reads the same key
 * to draw the page before the app loads; keep the two in step.
 */
const STORAGE_KEY = 'gyre.appearance';

const darkQuery = () => window.matchMedia('(prefers-color-scheme: dark)');

/** The appearance kept in this browser and applied to this page. */
export const browserAppearanceSource: AppearanceSource = {
  saved() {
    try {
      return parseAppearance(localStorage.getItem(STORAGE_KEY));
    } catch {
      return 'system';
    }
  },

  save(appearance) {
    try {
      localStorage.setItem(STORAGE_KEY, appearance);
    } catch {
      // Storage can be off; the choice then lasts until the page reloads.
    }
  },

  systemIsDark() {
    return darkQuery().matches;
  },

  watchSystem(listener) {
    const query = darkQuery();
    const onChange = (event: MediaQueryListEvent) => listener(event.matches);
    query.addEventListener('change', onChange);
    return () => query.removeEventListener('change', onChange);
  },

  // The stylesheet's `dark:` styles and colour scheme key off this.
  apply(theme) {
    document.documentElement.dataset.theme = theme;
  },
};
