import { render } from '@solidjs/web';
import { afterEach, expect, test, vi } from 'vitest';
import { InboxContext, type InboxSource } from '../context/inbox-context';
import type { Inbox } from '../core/email';
import { createFakeInboxSource } from '../tests/fake-inbox-source';
import { MailShell } from './mail-shell';

const inbox: Inbox = {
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
        <MailShell
          folderHref={(folder) => `/mail/${folder}`}
          labelHref={(id) => `/label/${id}`}
          composeHref="/compose"
        >
          <p>The page</p>
        </MailShell>
      </InboxContext>
    ),
    container
  );
}

/** The folder column's links: name and what is shown beside it. */
function menu() {
  const nav = document.querySelector('aside nav');
  return [...(nav?.querySelectorAll('a') ?? [])].map((link) => ({
    href: link.getAttribute('href'),
    text: link.textContent,
  }));
}

test('the folder column lists every Gmail folder beside the page', async () => {
  mount(createFakeInboxSource(inbox).source);

  await vi.waitFor(() => expect(menu()).toHaveLength(12));

  expect(menu().map((link) => link.href)).toEqual([
    '/mail/inbox',
    '/mail/starred',
    '/mail/important',
    '/mail/updates',
    '/mail/sent',
    '/mail/drafts',
    '/mail/all_mail',
    '/mail/spam',
    '/mail/trash',
    '/mail/social',
    '/mail/promotions',
    '/mail/forums',
  ]);
  expect(document.querySelector('aside')?.textContent).toContain('Categories');
  expect(document.body.textContent).toContain('The page');
});

test('each folder shows the count Gmail would, and none when there is none', async () => {
  mount(
    createFakeInboxSource(inbox, {
      counts: { inbox: 1234, drafts: 2, spam: 0 },
    }).source
  );

  await vi.waitFor(() => expect(menu()).toHaveLength(12));

  const text = (folder: string) =>
    menu().find((link) => link.href === `/mail/${folder}`)?.text;
  expect(text('inbox')).toBe(`Inbox${(1234).toLocaleString()} unread`);
  expect(text('drafts')).toBe('Drafts2 drafts');
  // Zero and no count both show nothing.
  expect(text('spam')).toBe('Spam');
  expect(text('sent')).toBe('Sent');
});

test('the labels the person made follow the categories, read only and nested', async () => {
  mount(
    createFakeInboxSource(inbox, {
      labels: [
        { id: 'Label_12', name: 'Receipts', unread: 3 },
        { id: 'Label_3', name: 'travel', unread: 0 },
        { id: 'Label_4', name: 'travel/2027', unread: 0 },
      ],
    }).source
  );

  await vi.waitFor(() => expect(menu()).toHaveLength(15));

  const labels = menu().slice(12);
  expect(labels.map((link) => link.href)).toEqual([
    '/label/Label_12',
    '/label/Label_3',
    '/label/Label_4',
  ]);
  // A nested label shows by its last part; the full name is its tooltip.
  expect(labels.map((link) => link.text)).toEqual([
    'Receipts3 unread',
    'travel',
    '2027',
  ]);
  const nested = document.querySelector('a[href="/label/Label_4"]');
  expect(nested?.getAttribute('title')).toBe('travel/2027');
  expect(document.querySelector('aside')?.textContent).toContain('Labels');
  // Read only: nothing in the menu makes, renames or removes a label. The
  // one button folds the labels away.
  expect(
    [...document.querySelectorAll('aside button')].map((button) =>
      button.getAttribute('aria-controls')
    )
  ).toEqual(['folder-menu-labels']);
});

test('without labels there is no Labels heading', async () => {
  mount(createFakeInboxSource(inbox).source);
  await vi.waitFor(() => expect(menu()).toHaveLength(12));

  expect(document.querySelector('aside')?.textContent).not.toContain('Labels');
});
