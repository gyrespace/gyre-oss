/** How the person wants the app to look: like their system, or always one way. */
export type Appearance = 'system' | 'light' | 'dark';

/** How the page is drawn. */
export type Theme = 'light' | 'dark';

/** The choices, in the order the menu lists them. */
export const APPEARANCES: readonly {
  readonly value: Appearance;
  readonly label: string;
}[] = [
  { value: 'system', label: 'System' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
];

/** A stored or untrusted value as a choice; anything unknown is `system`. */
export function parseAppearance(value: string | null | undefined): Appearance {
  return value === 'light' || value === 'dark' ? value : 'system';
}

/** How to draw the page for `appearance`, given whether the system is dark. */
export function themeFor(appearance: Appearance, systemIsDark: boolean): Theme {
  if (appearance === 'system') {
    return systemIsDark ? 'dark' : 'light';
  }
  return appearance;
}
