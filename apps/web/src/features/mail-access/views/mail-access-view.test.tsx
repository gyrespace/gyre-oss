import { render } from '@solidjs/web';
import { afterEach, expect, test, vi } from 'vitest';
import { MailAccessContext } from '../context/mail-access-context';
import type { MailAccess } from '../core/mail-access';
import { createMailAccess } from '../primitives/create-mail-access';
import { createFakeMailAccessSource } from '../tests/fake-mail-access-source';
import { MailAccessView } from './mail-access-view';

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(access: MailAccess | Error) {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => (
      <MailAccessContext
        value={createMailAccess(createFakeMailAccessSource(access))}
      >
        <MailAccessView signInUrl="/api/auth/google/login" />
      </MailAccessContext>
    ),
    container
  );
}

const text = () => document.body.textContent ?? '';
const connectLink = () =>
  [...document.querySelectorAll('a')].find(
    (link) => link.textContent === 'Connect Gmail'
  );

test('a connected mailbox shows until when, the permission and the import', async () => {
  mount({
    connected: true,
    connectedUntil: new Date(Date.now() + 40 * 60_000),
    import: {
      status: 'running',
      storedCount: 2500,
      inboxTotal: 7559,
      finishedAt: null,
    },
  });

  await vi.waitFor(() => expect(text()).toContain('Connected until'));
  expect(text()).toContain('Read, compose and send email');
  expect(text()).toContain('It cannot permanently delete mail.');
  expect(text()).toContain('Importing: 2,500 emails of about 7,559');
  expect(connectLink()).toBeUndefined();

  const manage = document.querySelector(
    'a[href="https://myaccount.google.com/connections"]'
  );
  expect(manage?.getAttribute('target')).toBe('_blank');
  expect(manage?.getAttribute('rel')).toBe('noopener noreferrer');
});

test('without access it says so and offers to connect through Google', async () => {
  mount({
    connected: false,
    connectedUntil: null,
    import: {
      status: 'access_not_granted',
      storedCount: 0,
      inboxTotal: null,
      finishedAt: null,
    },
  });

  await vi.waitFor(() =>
    expect(text()).toContain('Gmail access was not allowed when you signed in')
  );
  expect(connectLink()?.getAttribute('href')).toBe('/api/auth/google/login');
  expect(connectLink()?.getAttribute('target')).toBe('_self');
});

test('when it cannot be checked it says so, and the way to manage it stays', async () => {
  mount(new Error('offline'));

  await vi.waitFor(() =>
    expect(text()).toContain('Could not check your Gmail access.')
  );
  expect(
    document.querySelector('a[href="https://myaccount.google.com/connections"]')
  ).not.toBeNull();
});
