import { render } from '@solidjs/web';
import { afterEach, expect, test } from 'vitest';
import type { HandBack } from '../core/hand-back';
import { HandBackView } from './hand-back-view';

const CODE = 'Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0';

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function show(handBack: HandBack | null) {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(() => <HandBackView handBack={handBack} />, container);
  return container;
}

test('a finished sign-in offers to open the app with its code', () => {
  const page = show({ kind: 'code', code: CODE });

  expect(page.querySelector('h1')?.textContent).toBe('You’re signed in');
  expect(page.querySelector('a')?.getAttribute('href')).toBe(
    `gyre://signed-in?code=${CODE}`
  );
  // The code is in the link only, never shown on the page.
  expect(page.textContent).not.toContain(CODE);
});

test('a failed sign-in says why and goes back to the app', () => {
  const page = show({ kind: 'error', reason: 'unverified' });

  expect(page.querySelector('h1')?.textContent).toBe('Couldn’t sign in');
  expect(page.textContent).toContain('hasn’t verified');
  expect(page.querySelector('a')?.getAttribute('href')).toBe(
    'gyre://signed-in?error=unverified'
  );
});

test('with nothing to hand over, it points to the website', () => {
  const page = show(null);

  expect(page.querySelector('h1')?.textContent).toBe('Nothing to hand over');
  expect(page.querySelector('a')?.getAttribute('href')).toBe('/');
  expect(page.innerHTML).not.toContain('gyre://');
});
