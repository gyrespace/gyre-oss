import { render } from '@solidjs/web';
import { afterEach, expect, test } from 'vitest';
import { SignInCard } from './sign-in-card';

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function show(
  problem: string | null = null,
  deleted: { googleAccessRevoked: boolean } | null = null
) {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => (
      <SignInCard
        signInUrl="/api/auth/google/login"
        problem={problem}
        deleted={deleted}
      />
    ),
    container
  );
  return container.textContent ?? '';
}

test('the home page says what Gyre is, what it does and how it treats mail', () => {
  const text = show();

  expect(document.querySelector('h1')?.textContent).toBe(
    'Your Gmail and your notes, in one calm place'
  );
  expect(
    [...document.querySelectorAll('h2')].map((heading) => heading.textContent)
  ).toEqual([
    'What you can do',
    'Private by design',
    'How it works',
    'Ready to begin?',
  ]);
  // The statements Google's review compares with the app and its policy.
  expect(text).toContain('read, compose and send mail');
  expect(text).toContain('It cannot permanently delete anything.');
  expect(text).toContain('encrypted (AES-256)');
  expect(text).toContain('never used to train AI models');
  expect(document.querySelector('a[href="/privacy"]')?.textContent).toBe(
    'Read the Privacy Policy'
  );
});

test('every way in goes to Google, and leaves the app to get there', () => {
  show();

  const buttons = [...document.querySelectorAll('a')].filter((link) =>
    link.textContent?.includes('Continue with Google')
  );
  expect(buttons).toHaveLength(2);
  for (const button of buttons) {
    expect(button.getAttribute('href')).toBe('/api/auth/google/login');
    expect(button.getAttribute('target')).toBe('_self');
  }
});

test('a failed sign-in is explained above the button', () => {
  show('Google did not let Gyre in. Try again.');

  expect(document.querySelector('[role="alert"]')?.textContent).toBe(
    'Google did not let Gyre in. Try again.'
  );
});

test('after deleting, it says Google access was withdrawn too', () => {
  show(null, { googleAccessRevoked: true });

  const status = document.querySelector('[role="status"]')?.textContent ?? '';
  expect(status).toContain('Your account has been deleted.');
  expect(status).toContain(
    'its access to your Google account has been withdrawn'
  );
  expect(
    document.querySelector('a[href="https://myaccount.google.com/connections"]')
  ).toBeNull();
});

test('after deleting without withdrawing, it says where to remove the access', () => {
  show(null, { googleAccessRevoked: false });

  const status = document.querySelector('[role="status"]');
  expect(status?.textContent).toContain('could not withdraw its access');
  const link = status?.querySelector(
    'a[href="https://myaccount.google.com/connections"]'
  );
  expect(link?.getAttribute('target')).toBe('_blank');
});

test('with no deletion there is no notice', () => {
  show();

  expect(document.querySelector('[role="status"]')).toBeNull();
});
