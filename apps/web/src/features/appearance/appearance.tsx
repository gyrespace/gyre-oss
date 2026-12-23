import type { ParentComponent } from 'solid-js';
import { AppearanceContext } from './context/appearance-context';
import { createAppearance } from './primitives/create-appearance';
import { browserAppearanceSource } from './queries/browser-appearance-source';

/**
 * The appearance feature as the app mounts it: one appearance for the
 * whole page, kept in this browser.
 */
export const AppearanceProvider: ParentComponent = (props) => (
  <AppearanceContext value={createAppearance(browserAppearanceSource)}>
    {props.children}
  </AppearanceContext>
);
