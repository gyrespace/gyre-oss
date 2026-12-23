import type { AppearanceSource } from '../context/appearance-context';
import type { Appearance, Theme } from '../core/appearance';

/** An in-memory `AppearanceSource`: `setSystemDark` plays the system changing. */
export function createFakeAppearanceSource(
  options: { saved?: Appearance; systemIsDark?: boolean } = {}
) {
  let saved = options.saved ?? 'system';
  let systemIsDark = options.systemIsDark ?? false;
  const listeners = new Set<(isDark: boolean) => void>();
  const applied: Theme[] = [];

  const source: AppearanceSource = {
    saved: () => saved,
    save: (appearance) => {
      saved = appearance;
    },
    systemIsDark: () => systemIsDark,
    watchSystem(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    apply: (theme) => {
      applied.push(theme);
    },
  };

  return {
    source,
    setSystemDark(isDark: boolean) {
      systemIsDark = isDark;
      for (const listener of listeners) {
        listener(isDark);
      }
    },
    saved: () => saved,
    /** The theme the page is drawn in now. */
    theme: () => applied.at(-1),
    watching: () => listeners.size,
  };
}
