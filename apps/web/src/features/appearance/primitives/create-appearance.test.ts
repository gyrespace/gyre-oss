import { createRoot, flush } from 'solid-js';
import { expect, test } from 'vitest';
import { createFakeAppearanceSource } from '../tests/fake-appearance-source';
import { createAppearance } from './create-appearance';

function start(fake: ReturnType<typeof createFakeAppearanceSource>) {
  return createRoot((dispose) => {
    const state = createAppearance(fake.source);
    flush();
    return { state, dispose };
  });
}

test('the saved choice is drawn at once, and a new one is drawn and saved', () => {
  const fake = createFakeAppearanceSource({ saved: 'dark' });
  const { state, dispose } = start(fake);
  expect(state.appearance()).toBe('dark');
  expect(fake.theme()).toBe('dark');

  state.setAppearance('light');
  flush();
  expect(fake.theme()).toBe('light');
  expect(fake.saved()).toBe('light');
  dispose();
});

test('the theme drawn is readable: the choice, or the system’s for system', () => {
  const fake = createFakeAppearanceSource({ systemIsDark: true });
  const { state, dispose } = start(fake);
  expect(state.theme()).toBe('dark');

  state.setAppearance('light');
  flush();
  expect(state.theme()).toBe('light');
  dispose();
});

test('system follows the system as it changes; a fixed choice does not', () => {
  const fake = createFakeAppearanceSource({ systemIsDark: false });
  const { state, dispose } = start(fake);
  expect(fake.theme()).toBe('light');

  fake.setSystemDark(true);
  flush();
  expect(fake.theme()).toBe('dark');

  state.setAppearance('light');
  flush();
  fake.setSystemDark(false);
  fake.setSystemDark(true);
  flush();
  expect(fake.theme()).toBe('light');

  dispose();
  expect(fake.watching()).toBe(0);
});
