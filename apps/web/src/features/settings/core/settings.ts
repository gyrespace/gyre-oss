/** A section of the settings page. */
export type SettingsTab = 'account' | 'appearance' | 'about';

/** The settings page's tabs, in the order they are shown. */
export const SETTINGS_TABS: readonly {
  readonly tab: SettingsTab;
  readonly name: string;
}[] = [
  { tab: 'account', name: 'Account' },
  { tab: 'appearance', name: 'Appearance' },
  { tab: 'about', name: 'About' },
];

/** The tabs' names as addresses spell them. */
export const SETTINGS_TAB_NAMES: readonly SettingsTab[] = SETTINGS_TABS.map(
  (entry) => entry.tab
);

/** Whether `value` names a settings tab. */
export function isSettingsTab(value: unknown): value is SettingsTab {
  return SETTINGS_TAB_NAMES.some((tab) => tab === value);
}

/**
 * The pages that had addresses of their own before Settings, and the tab
 * that now holds each.
 */
export const FORMER_PAGES: Readonly<Record<string, SettingsTab>> = {
  '/profile': 'account',
  '/appearance': 'appearance',
};

/**
 * The tab an address opens: the one it names, the one a former page now
 * lives in, or Account.
 */
export function tabFor(
  named: string | undefined,
  pathname: string
): SettingsTab {
  if (isSettingsTab(named)) {
    return named;
  }
  return FORMER_PAGES[pathname] ?? 'account';
}
