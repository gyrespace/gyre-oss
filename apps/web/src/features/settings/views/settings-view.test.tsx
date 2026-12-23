import { AboutContext } from '@app/features/about/context/about-context';
import { createAbout } from '@app/features/about/primitives/create-about';
import { createFakeAboutSource } from '@app/features/about/tests/fake-about-source';
import { AppearanceContext } from '@app/features/appearance/context/appearance-context';
import { createAppearance } from '@app/features/appearance/primitives/create-appearance';
import { createFakeAppearanceSource } from '@app/features/appearance/tests/fake-appearance-source';
import { SessionContext } from '@app/features/auth/context/session-context';
import type { User } from '@app/features/auth/core/user';
import { createSession } from '@app/features/auth/primitives/create-session';
import { createFakeAuthSource } from '@app/features/auth/tests/fake-auth-source';
import { MailAccessContext } from '@app/features/mail-access/context/mail-access-context';
import { createMailAccess } from '@app/features/mail-access/primitives/create-mail-access';
import { createFakeMailAccessSource } from '@app/features/mail-access/tests/fake-mail-access-source';
import { render } from '@solidjs/web';
import { Loading } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import type { SettingsTab } from '../core/settings';
import { SettingsView } from './settings-view';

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

function mount(tab: SettingsTab) {
  const container = document.createElement('div');
  document.body.append(container);
  const appearance = createFakeAppearanceSource({ saved: 'light' });
  const about = createFakeAboutSource(
    { version: '0.1.0', commit: 'a1b2c3d' },
    { version: '0.1.0', commit: 'a1b2c3d' }
  );

  const mailAccess = createFakeMailAccessSource({
    connected: true,
    connectedUntil: new Date(Date.now() + 40 * 60_000),
    import: {
      status: 'completed',
      storedCount: 5100,
      inboxTotal: null,
      finishedAt: null,
    },
  });

  dispose = render(
    () => (
      <SessionContext
        value={createSession(createFakeAuthSource({ user: ada }).source)}
      >
        <AppearanceContext value={createAppearance(appearance.source)}>
          <AboutContext value={createAbout(about)}>
            <MailAccessContext value={createMailAccess(mailAccess)}>
              <Loading>
                <SettingsView
                  tab={tab}
                  tabHref={(name) => `/settings/${name}`}
                  backHref="/"
                />
              </Loading>
            </MailAccessContext>
          </AboutContext>
        </AppearanceContext>
      </SessionContext>
    ),
    container
  );
}

function tabs() {
  return [
    ...document.querySelectorAll<HTMLAnchorElement>(
      'nav[aria-label="Settings"] a'
    ),
  ];
}

test('settings lists its sections down the side, with a way back', async () => {
  mount('account');
  await vi.waitFor(() => expect(document.querySelector('h1')).not.toBeNull());

  expect(
    tabs().map((link) => [link.textContent?.trim(), link.getAttribute('href')])
  ).toEqual([
    ['Account', '/settings/account'],
    ['Appearance', '/settings/appearance'],
    ['About', '/settings/about'],
  ]);
  expect(tabs()[0]?.getAttribute('aria-current')).toBe('page');
  expect(tabs()[1]?.getAttribute('aria-current')).toBeNull();
  expect(
    document.querySelector('a[aria-label="Back to Gyre"]')?.getAttribute('href')
  ).toBe('/');
});

test('the Account tab holds the profile, Gmail access, signing out and deleting the account', async () => {
  mount('account');

  await vi.waitFor(() =>
    expect(document.querySelector('input[name="name"]')).not.toBeNull()
  );
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('5,100 emails imported')
  );
  expect(document.querySelector('h1')?.textContent).toBe('Account');
  const headings = [...document.querySelectorAll('h2')].map(
    (h) => h.textContent
  );
  expect(headings.indexOf('Gmail access')).toBeGreaterThan(
    headings.indexOf('Profile')
  );
  expect(headings.indexOf('Gmail access')).toBeLessThan(
    headings.indexOf('Sign out')
  );
  const text = document.body.textContent ?? '';
  expect(text).toContain('Profile picture');
  expect(text).toContain('ada@example.com');
  expect(text).toContain('Sign out of Gyre in this browser.');
  expect(text).toContain('Delete account');
});

test('the Appearance tab holds the theme choice', async () => {
  mount('appearance');

  await vi.waitFor(() =>
    expect(document.querySelector('h1')?.textContent).toBe('Appearance')
  );
  const light = document.querySelector<HTMLInputElement>(
    'input[value="light"]'
  );
  expect(light?.checked).toBe(true);
  expect(document.querySelector('input[name="name"]')).toBeNull();
});

test('the About tab shows which release of the web app is running', async () => {
  mount('about');

  await vi.waitFor(() =>
    expect(document.querySelector('h1')?.textContent).toBe('About')
  );
  await vi.waitFor(() =>
    expect(document.querySelectorAll('dd')[0]?.textContent).toBe('0.1.0')
  );
  // Only the web app: the server's release is not listed.
  expect(document.querySelectorAll('dd')).toHaveLength(1);
  expect(
    [...document.querySelectorAll('dt')].map((term) => term.textContent)
  ).toEqual(['Web app']);
  expect(document.querySelector('input[name="name"]')).toBeNull();
});
