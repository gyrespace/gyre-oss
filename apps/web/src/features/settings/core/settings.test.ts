import { expect, test } from 'vitest';
import { isSettingsTab, SETTINGS_TABS, tabFor } from './settings';

test('the tabs are Account, Appearance and About, in that order', () => {
  expect(SETTINGS_TABS.map((entry) => entry.name)).toEqual([
    'Account',
    'Appearance',
    'About',
  ]);
});

test('only the tabs’ own names are tabs', () => {
  expect(isSettingsTab('account')).toBe(true);
  expect(isSettingsTab('Account')).toBe(false);
  expect(isSettingsTab('profile')).toBe(false);
  expect(isSettingsTab(undefined)).toBe(false);
});

test('an address opens the tab it names, a former page its tab, else Account', () => {
  expect(tabFor('appearance', '/settings/appearance')).toBe('appearance');
  expect(tabFor('about', '/settings/about')).toBe('about');
  expect(tabFor(undefined, '/settings')).toBe('account');
  expect(tabFor(undefined, '/profile')).toBe('account');
  expect(tabFor(undefined, '/appearance')).toBe('appearance');
});
