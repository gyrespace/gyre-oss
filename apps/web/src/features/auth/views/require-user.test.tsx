import { render } from '@solidjs/web';
import { Loading } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import { type AuthSource, SessionContext } from '../context/session-context';
import type { User } from '../core/user';
import { createSession } from '../primitives/create-session';
import { createFakeAuthSource } from '../tests/fake-auth-source';
import { RequireUser } from './require-user';
import { SessionMenu } from './session-menu';
import { SignedIn } from './signed-in';

const ada: User = {
  id: 'user-1',
  email: 'ada@example.com',
  name: 'Ada Lovelace',
  avatarUrl: null,
};

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

/**
 * Mount a header (navigation and menu) and a private page, the way the app
 * arranges them.
 */
function mount(source: AuthSource) {
  const container = document.createElement('div');
  document.body.append(container);

  const App = () => {
    const session = createSession(source);

    return (
      <SessionContext value={session}>
        <Loading fallback={<p>Loading…</p>}>
          <header>
            <SignedIn>
              <nav>Inbox Compose Notes</nav>
            </SignedIn>
            <SessionMenu settingsHref="/settings" />
          </header>
          <RequireUser>
            <p>Private notes</p>
          </RequireUser>
        </Loading>
      </SessionContext>
    );
  };

  dispose = render(() => <App />, container);
}

function signInLink() {
  return [...document.querySelectorAll('a')].find((link) =>
    link.textContent?.includes('Continue with Google')
  );
}

function accountButton() {
  return document.querySelector<HTMLButtonElement>(
    'button[aria-haspopup="menu"]'
  );
}

function signOutButton() {
  return [...document.querySelectorAll('button')].find((button) =>
    button.textContent?.includes('Sign out')
  );
}

function click(element: Element | null | undefined) {
  element?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
}

/** Open the account menu and wait for its sign-out item. */
async function openAccountMenu() {
  await vi.waitFor(() => expect(accountButton()).not.toBeNull());
  click(accountButton());
  await vi.waitFor(() => expect(signOutButton()).toBeDefined());
}

test('a signed-out visitor gets the sign-in card, not the page', async () => {
  mount(createFakeAuthSource().source);

  await vi.waitFor(() => expect(signInLink()).toBeDefined());

  const link = signInLink();
  expect(link?.getAttribute('href')).toBe('/api/auth/google/login');
  // Without `target` the client-side router would swallow the navigation.
  expect(link?.getAttribute('target')).toBe('_self');
  expect(document.body.textContent).not.toContain('Private notes');
  expect(accountButton()).toBeNull();
  // Nothing to navigate to without an account.
  expect(document.querySelector('nav')).toBeNull();
});

test('a signed-in user sees the page and who they are', async () => {
  mount(createFakeAuthSource({ user: ada }).source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Private notes')
  );

  // The header shows only the avatar; the name is its label and is in
  // the menu.
  expect(accountButton()?.textContent).toBe('A');
  expect(accountButton()?.getAttribute('aria-label')).toBe(
    'Account: Ada Lovelace'
  );
  expect(signOutButton()).toBeUndefined();
  expect(signInLink()).toBeUndefined();
  expect(document.querySelector('nav')?.textContent).toBe(
    'Inbox Compose Notes'
  );
});

test('a failed sign-in is explained on the sign-in card', async () => {
  mount(createFakeAuthSource({ signInFailure: 'failed' }).source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Sign-in did not complete. Try again.'
    )
  );
});

test('an unverified Google account is told what to do', async () => {
  mount(createFakeAuthSource({ signInFailure: 'unverified' }).source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('has not verified')
  );
});

test('signing out hides the page and shows the sign-in card', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await openAccountMenu();

  click(signOutButton());

  await vi.waitFor(() => expect(signInLink()).toBeDefined());
  expect(document.body.textContent).not.toContain('Private notes');
  expect(document.querySelector('nav')).toBeNull();
  expect(fake.signOuts()).toBe(1);
});

test('a failed sign-out says so and keeps the user signed in', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await openAccountMenu();

  fake.failNextSignOut('Something went wrong. Try again.');
  click(signOutButton());

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Something went wrong. Try again.'
    )
  );
  expect(document.body.textContent).toContain('Private notes');
});

// ---- The account menu ---------------------------------------------------------

test('the avatar opens a menu with who is signed in and the way out', async () => {
  mount(createFakeAuthSource({ user: ada }).source);
  await vi.waitFor(() => expect(accountButton()).not.toBeNull());

  expect(accountButton()?.getAttribute('aria-expanded')).toBe('false');
  expect(document.querySelector('[role="menu"]')).toBeNull();

  await openAccountMenu();

  const menu = document.querySelector('[role="menu"]');
  expect(accountButton()?.getAttribute('aria-expanded')).toBe('true');
  expect(menu?.textContent).toContain('Ada Lovelace');
  expect(menu?.textContent).toContain('ada@example.com');
  expect(signOutButton()?.getAttribute('role')).toBe('menuitem');

  const links = [...(menu?.querySelectorAll('a') ?? [])];
  // Settings, then the way out: profile and appearance live in Settings.
  expect(links.map((link) => link.textContent?.trim())).toEqual(['Settings']);
  const settings = links[0];
  expect(settings?.getAttribute('href')).toBe('/settings');
  expect(settings?.getAttribute('role')).toBe('menuitem');
  // Keyboard users land on the first item.
  expect(document.activeElement).toBe(settings);
});

test('the menu closes on Escape, a second click, or a click elsewhere', async () => {
  mount(createFakeAuthSource({ user: ada }).source);

  await openAccountMenu();
  document.activeElement?.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })
  );
  await vi.waitFor(() => expect(signOutButton()).toBeUndefined());
  // Focus goes back to where the menu came from.
  expect(document.activeElement).toBe(accountButton());

  await openAccountMenu();
  click(accountButton());
  await vi.waitFor(() => expect(signOutButton()).toBeUndefined());

  await openAccountMenu();
  document.body.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
  await vi.waitFor(() => expect(signOutButton()).toBeUndefined());
  expect(accountButton()?.getAttribute('aria-expanded')).toBe('false');
});
