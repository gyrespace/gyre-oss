import { expect, test } from 'vitest';
import { parseAppearance, themeFor } from './appearance';

test('a stored value becomes a choice, and anything unknown is system', () => {
  expect(parseAppearance('light')).toBe('light');
  expect(parseAppearance('dark')).toBe('dark');
  expect(parseAppearance('system')).toBe('system');
  for (const value of [null, undefined, '', 'Dark', 'blue']) {
    expect(parseAppearance(value)).toBe('system');
  }
});

test('system follows the system; light and dark ignore it', () => {
  expect(themeFor('system', true)).toBe('dark');
  expect(themeFor('system', false)).toBe('light');
  expect(themeFor('light', true)).toBe('light');
  expect(themeFor('dark', false)).toBe('dark');
});
