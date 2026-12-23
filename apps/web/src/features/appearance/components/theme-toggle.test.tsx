import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, expect, test } from 'vitest';
import { AppearanceContext } from '../context/appearance-context';
import { createAppearance } from '../primitives/create-appearance';
import { createFakeAppearanceSource } from '../tests/fake-appearance-source';
import { ThemeToggle } from './theme-toggle';

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(fake: ReturnType<typeof createFakeAppearanceSource>) {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => (
      <AppearanceContext value={createAppearance(fake.source)}>
        <ThemeToggle />
      </AppearanceContext>
    ),
    container
  );
  flush();
}

const button = () => document.querySelector('button');

test('on a light page it offers dark, and a click draws and saves dark', () => {
  const fake = createFakeAppearanceSource({ systemIsDark: false });
  mount(fake);
  expect(button()?.getAttribute('aria-label')).toBe('Switch to dark mode');

  button()?.click();
  flush();

  expect(fake.theme()).toBe('dark');
  expect(fake.saved()).toBe('dark');
  expect(button()?.getAttribute('aria-label')).toBe('Switch to light mode');
});

test('following a dark system, a click switches to light and keeps it', () => {
  const fake = createFakeAppearanceSource({ systemIsDark: true });
  mount(fake);
  expect(button()?.getAttribute('aria-label')).toBe('Switch to light mode');

  button()?.click();
  flush();

  expect(fake.theme()).toBe('light');
  expect(fake.saved()).toBe('light');
});
