import { createEffect, createSignal, onSettled } from 'solid-js';
import type {
  AppearanceSource,
  AppearanceState,
} from '../context/appearance-context';
import { type Appearance, themeFor } from '../core/appearance';

/**
 * The page's appearance as reactive state: the saved choice, the system's
 * setting while the choice follows it, and the page drawn to match.
 */
export function createAppearance(source: AppearanceSource): AppearanceState {
  const [appearance, setChoice] = createSignal<Appearance>(source.saved());
  const [systemIsDark, setSystemIsDark] = createSignal(source.systemIsDark());

  // Follow the system's setting as it changes, for as long as the page is up.
  onSettled(() => source.watchSystem((isDark) => setSystemIsDark(isDark)));

  const theme = () => themeFor(appearance(), systemIsDark());

  createEffect(theme, (drawn) => source.apply(drawn));

  return {
    appearance,
    theme,
    setAppearance: (next) => {
      setChoice(next);
      source.save(next);
    },
  };
}
