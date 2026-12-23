import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import { InboxContext, type InboxSource } from '../context/inbox-context';
import type { Inbox } from '../core/email';
import { createFakeInboxSource } from '../tests/fake-inbox-source';
import { ComposeView } from './compose-view';

const connected: Inbox = {
  mailboxConnected: true,
  import: { status: 'never_run' },
  conversations: [],
  hasMore: false,
};

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(source: InboxSource) {
  const container = document.createElement('div');
  document.body.append(container);

  dispose = render(
    () => (
      <InboxContext value={source}>
        <ComposeView reconnectUrl="/api/auth/google/login" inboxHref="/" />
      </InboxContext>
    ),
    container
  );
}

function field(name: 'to' | 'subject' | 'body') {
  const element = document.querySelector<
    HTMLInputElement | HTMLTextAreaElement
  >(`[name="${name}"]`);

  if (!element) {
    throw new Error(`${name} field not found`);
  }

  return element;
}

function type(name: 'to' | 'subject' | 'body', value: string) {
  const element = field(name);
  element.value = value;
  element.dispatchEvent(new InputEvent('input', { bubbles: true }));
}

/** Fill in the form and submit it, the way a person would. */
function write(draft: { to: string; subject: string; body: string }) {
  type('to', draft.to);
  type('subject', draft.subject);
  type('body', draft.body);

  // A signal write is visible to reads only after a flush. In a browser the
  // keystrokes and the submit are separate tasks; here they are one.
  flush();
  document.querySelector('form')?.requestSubmit();
}

async function formReady() {
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
}

const lunch = {
  to: 'grace@example.com',
  subject: 'Lunch?',
  body: 'Noon at the usual place.',
};

test('a written message is sent, confirmed, and the form is cleared', async () => {
  const fake = createFakeInboxSource(connected);
  mount(fake.source);
  await formReady();

  write(lunch);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Message sent.')
  );
  expect(fake.sent()).toEqual([lunch]);
  expect(field('to').value).toBe('');
  expect(field('subject').value).toBe('');
  expect(field('body').value).toBe('');
});

test('a message with no recipient is not sent', async () => {
  const fake = createFakeInboxSource(connected);
  mount(fake.source);
  await formReady();

  write({ ...lunch, to: '  ' });

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Add at least one recipient.')
  );
  expect(fake.sent()).toEqual([]);
});

test('a refused message shows why and keeps what was written', async () => {
  const fake = createFakeInboxSource(connected);
  mount(fake.source);
  await formReady();

  fake.failNextSend(
    '"grace" is not an email address; use the form name@example.com'
  );
  write({ ...lunch, to: 'grace' });

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('is not an email address')
  );
  expect(document.body.textContent).not.toContain('Message sent.');
  expect(field('to').value).toBe('grace');
  expect(field('body').value).toBe('Noon at the usual place.');
});

test('with Gmail disconnected there is a reconnect link and no form', async () => {
  const fake = createFakeInboxSource({ ...connected, mailboxConnected: false });
  mount(fake.source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Gmail is not connected, so messages cannot be sent.'
    )
  );

  const link = document.querySelector<HTMLAnchorElement>(
    'a[href="/api/auth/google/login"]'
  );
  expect(link?.textContent).toBe('Reconnect Gmail');
  expect(link?.getAttribute('target')).toBe('_self');
  expect(document.querySelector('form')).toBeNull();
});

test('a connection lost while writing is explained and the text is kept', async () => {
  const fake = createFakeInboxSource(connected);
  mount(fake.source);
  await formReady();

  // The hour ran out between opening the page and pressing Send.
  fake.disconnect();
  write(lunch);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Gmail is not connected, so messages cannot be sent.'
    )
  );
  expect(fake.sent()).toEqual([]);
  expect(field('body').value).toBe('Noon at the usual place.');
});
