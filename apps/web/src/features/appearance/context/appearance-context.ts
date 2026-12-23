import { type Accessor, createContext } from 'solid-js';
import type { Appearance, Theme } from '../core/appearance';

/**
 * What the appearance feature needs from the browser.
 *
 * `queries/browser-appearance-source.ts` implements it; tests pass a fake.
 */
export type AppearanceSource = {
  /** The choice saved in this browser, or `system`. */
  saved(): Appearance;
  /** Remember `appearance` in this browser. */
  save(appearance: Appearance): void;
  /** Whether the system is set to dark. */
  systemIsDark(): boolean;
  /** Call `listener` whenever the system setting changes. Returns a stop function. */
  watchSystem(listener: (isDark: boolean) => void): () => void;
  /** Draw the page in `theme`. */
  apply(theme: Theme): void;
};

/** The appearance shared by the whole page. */
export type AppearanceState = {
  /** The person's choice. */
  appearance: Accessor<Appearance>;
  /** How the page is drawn now: the choice, or the system's for `system`. */
  theme: Accessor<Theme>;
  /** Change it, apply it at once and remember it. */
  setAppearance: (appearance: Appearance) => void;
};

export const AppearanceContext = createContext<AppearanceState>();
