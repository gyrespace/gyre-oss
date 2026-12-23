import { render } from '@solidjs/web';
import { createSignal } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import { InboxContext, type InboxSource } from '../context/inbox-context';
import { type Email, type Inbox, type MailView, single } from '../core/email';
import { createFakeInboxSource } from '../tests/fake-inbox-source';
import { InboxView } from './inbox-view';

const fromAda: Email = {
  id: 'email-1',
  senderName: 'Ada Lovelace',
  senderAddress: 'ada@example.com',
  subject: 'Notes on the engine',
  snippet: 'I have finished the table',
  receivedAt: new Date(2026, 11, 14, 9, 5),
  unread: true,
  recipients: 'me@example.com',
};

const fromGrace: Email = {
  id: 'email-2',
  senderName: '',
  senderAddress: 'grace@example.com',
  subject: '',
  snippet: 'See attached',
  receivedAt: new Date(2026, 11, 13, 17, 30),
  unread: false,
  recipients: 'me@example.com',
};

const imported = (...emails: Email[]): Inbox => ({
  mailboxConnected: true,
  import: {
    status: 'completed',
    storedCount: emails.length,
    finishedAt: new Date(2026, 11, 14, 10, 0),
  },
  conversations: emails.map(single),
  hasMore: false,
});

/** An inbox whose import is in `import`'s state, holding `emails`. */
const inState = (import_: Inbox['import'], ...emails: Email[]): Inbox => ({
  mailboxConnected: import_.status === 'running',
  import: import_,
  conversations: emails.map(single),
  hasMore: false,
});

/** `count` distinct emails, newest first. */
const manyEmails = (count: number): Email[] =>
  Array.from({ length: count }, (_, n) => ({
    ...fromAda,
    id: `email-${n}`,
    subject: `Mail ${n}`,
    receivedAt: new Date(2026, 11, 14, 9, 0, -n),
  }));

/** Make the tab hidden or visible, the way the browser announces it. */
function setVisibility(state: 'hidden' | 'visible') {
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    get: () => state,
  });
  document.dispatchEvent(new Event('visibilitychange'));
}

let dispose: (() => void) | undefined;

afterEach(() => {
  setVisibility('visible');
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(
  source: InboxSource,
  view: MailView = { kind: 'folder', folder: 'inbox' },
  showImportProgress = false
) {
  const container = document.createElement('div');
  document.body.append(container);

  dispose = render(
    () => (
      <InboxContext value={source}>
        <InboxView
          view={view}
          reconnectUrl="/api/auth/google/login"
          composeHref="/compose"
          emailHref={(id) => `/emails/${id}`}
          pollIntervalMs={10}
          showImportProgress={showImportProgress}
        />
      </InboxContext>
    ),
    container
  );
}

function rows() {
  return [...document.querySelectorAll('li')].map(
    (row) => row.textContent ?? ''
  );
}

function reconnectLink() {
  return document.querySelector<HTMLAnchorElement>(
    'a[href="/api/auth/google/login"]'
  );
}

function reconnectLinks() {
  return [
    ...document.querySelectorAll<HTMLAnchorElement>(
      'a[href="/api/auth/google/login"]'
    ),
  ].map((link) => link.textContent);
}

test('imported emails are listed with sender and subject', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);

  expect(document.body.textContent).toContain('Loading your inbox…');
  await vi.waitFor(() => expect(rows()).toHaveLength(2));

  const [first, second] = rows();
  expect(first).toContain('Ada Lovelace');
  expect(first).toContain('(unread)');
  expect(first).toContain('Notes on the engine');
  // No preview of the text.
  expect(first).not.toContain('I have finished the table');

  // No name and no subject: the address and a placeholder stand in.
  expect(second).toContain('grace@example.com');
  expect(second).toContain('(no subject)');
  expect(second).not.toContain('(unread)');

  // A finished import shows no status line.
  expect(document.body.textContent).not.toContain('imported');
});

const importing = inState({
  status: 'running',
  storedCount: 1200,
  inboxTotal: 25000,
});

test('a running import shows its progress, and new mail appears as it lands', async () => {
  const fake = createFakeInboxSource(importing);
  mount(fake.source, undefined, true);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Importing your inbox from Gmail… 1,200 of about 25,000 so far.'
    )
  );
  expect(rows()).toHaveLength(0);

  // The server stores mail; the page finds out by asking again on its own.
  fake.nowAnswers(imported(fromAda));
  await vi.waitFor(() => expect(rows()).toHaveLength(1));
  expect(document.body.textContent).not.toContain('Importing your inbox');

  fake.nowAnswers(imported(fromGrace, fromAda));
  await vi.waitFor(() => expect(rows()).toHaveLength(2));
});

test('a paused import says how far it got and offers to continue', async () => {
  mount(
    createFakeInboxSource(
      inState({ status: 'paused', storedCount: 500, inboxTotal: 2000 }, fromAda)
    ).source,
    undefined,
    true
  );

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Imported 500 of about 2,000 emails.'
    )
  );
  expect(reconnectLinks()).toContain('Continue importing');
  // Without `target` the client-side router would swallow the navigation.
  expect(reconnectLink()?.getAttribute('target')).toBe('_self');
});

test('a new account shows it is loading until its first mail arrives', async () => {
  const fake = createFakeInboxSource(importing);
  mount(fake.source);

  // No mail yet, the import running: "loading", not an empty page, and
  // still no progress line or count in production.
  await vi.waitFor(() =>
    expect(document.querySelector('[role="status"]')?.textContent).toBe(
      'Loading your inbox…'
    )
  );
  expect(document.body.textContent).not.toContain('Importing your inbox');
  expect(document.body.textContent).not.toContain('1,200');

  // Mail shows up as it is copied, and the indicator goes.
  fake.nowAnswers(
    inState({ status: 'running', storedCount: 1, inboxTotal: 25000 }, fromAda)
  );
  await vi.waitFor(() => expect(rows()).toHaveLength(1));
  expect(document.body.textContent).not.toContain('Loading your inbox…');
});

test('a finished import with no mail says the inbox is empty, not loading', async () => {
  mount(
    createFakeInboxSource(
      inState({
        status: 'completed',
        storedCount: 0,
        finishedAt: new Date(2026, 11, 14),
      })
    ).source
  );

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Your inbox is empty.')
  );
  expect(document.body.textContent).not.toContain('Loading');
});

test('without progress, a paused import still offers to continue', async () => {
  mount(
    createFakeInboxSource(
      inState({ status: 'paused', storedCount: 500, inboxTotal: 2000 }, fromAda)
    ).source
  );

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Part of your inbox is imported. The rest waits until Gmail is connected again.'
    )
  );
  expect(document.body.textContent).not.toContain('2,000');
  expect(reconnectLinks()).toContain('Continue importing');
});

test('a connected inbox keeps asking for new mail, even after the import is done', async () => {
  const fake = createFakeInboxSource(imported(fromAda));
  mount(fake.source);
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  const loadsWhenDone = fake.loads();
  await vi.waitFor(() =>
    expect(fake.loads()).toBeGreaterThan(loadsWhenDone + 2)
  );
});

test('asking stops once Gmail is disconnected and nothing is importing', async () => {
  const fake = createFakeInboxSource(importing);
  mount(fake.source);
  await vi.waitFor(() => expect(fake.loads()).toBeGreaterThan(2));

  fake.nowAnswers({ ...imported(fromAda), mailboxConnected: false });
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  const loadsWhenDone = fake.loads();
  // Several poll intervals later, nothing more was asked.
  await new Promise((resolve) => setTimeout(resolve, 60));

  expect(fake.loads()).toBe(loadsWhenDone);
});

test('a hidden tab stops asking and catches up as soon as it is shown', async () => {
  const fake = createFakeInboxSource(imported(fromAda));
  mount(fake.source);
  await vi.waitFor(() => expect(fake.loads()).toBeGreaterThan(2));

  setVisibility('hidden');
  const loadsWhenHidden = fake.loads();
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(fake.loads()).toBe(loadsWhenHidden);

  fake.nowAnswers(imported(fromGrace, fromAda));
  setVisibility('visible');

  await vi.waitFor(() => expect(rows()).toHaveLength(2));
});

test('older emails are listed a hundred at a time', async () => {
  const fake = createFakeInboxSource(imported(...manyEmails(250)));
  mount(fake.source);
  await vi.waitFor(() => expect(rows()).toHaveLength(100));

  const showOlder = () =>
    [...document.querySelectorAll('button')].find((button) =>
      button.textContent?.includes('Show older emails')
    );

  showOlder()?.click();
  await vi.waitFor(() => expect(rows()).toHaveLength(200));

  showOlder()?.click();
  await vi.waitFor(() => expect(rows()).toHaveLength(250));

  // Everything is shown: nothing older to ask for.
  expect(showOlder()).toBeUndefined();
  expect(fake.limits()).toContain(300);
});

test('a page that is closed mid-import stops asking', async () => {
  const fake = createFakeInboxSource(importing);
  mount(fake.source);
  await vi.waitFor(() => expect(fake.loads()).toBeGreaterThan(2));

  dispose?.();
  dispose = undefined;

  const loadsWhenClosed = fake.loads();
  await new Promise((resolve) => setTimeout(resolve, 60));

  expect(fake.loads()).toBe(loadsWhenClosed);
});

test('an inbox with no mail says it is empty', async () => {
  mount(createFakeInboxSource(imported()).source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Your inbox is empty.')
  );
});

test('missing Gmail access is explained with a way to grant it', async () => {
  mount(
    createFakeInboxSource(inState({ status: 'access_not_granted' })).source
  );

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Gyre was not given access to your Gmail'
    )
  );
  expect(reconnectLink()?.textContent).toBe('Allow access');
  expect(document.body.textContent).not.toContain('Your inbox is empty.');
});

test('a failed import keeps the earlier mail and offers a retry', async () => {
  mount(
    createFakeInboxSource(
      inState({ status: 'failed', storedCount: 1 }, fromAda)
    ).source
  );

  await vi.waitFor(() => expect(rows()).toHaveLength(1));
  expect(document.body.textContent).toContain(
    'The import stopped after 1 email.'
  );
  expect(reconnectLinks()).toContain('Try again');
});

test('someone who has never imported is offered the import', async () => {
  mount(createFakeInboxSource(inState({ status: 'never_run' })).source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'No mail has been imported yet.'
    )
  );
  expect(reconnectLink()?.textContent).toBe('Import from Gmail');
});

test('each email links to its own page and the page links to compose', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);
  await vi.waitFor(() => expect(rows()).toHaveLength(2));

  const links = [...document.querySelectorAll('li a')].map((link) =>
    link.getAttribute('href')
  );
  expect(links).toEqual(['/emails/email-1', '/emails/email-2']);

  const compose = [...document.querySelectorAll('a')].find(
    (link) => link.textContent?.trim() === 'Compose'
  );
  expect(compose?.getAttribute('href')).toBe('/compose');
});

test('mail that outlived the Gmail connection says what no longer works', async () => {
  mount(
    createFakeInboxSource({ ...imported(fromAda), mailboxConnected: false })
      .source
  );
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  expect(document.body.textContent).toContain(
    'Gmail is no longer connected, so messages cannot be opened or sent.'
  );
  expect(reconnectLinks()).toContain('Reconnect Gmail');
});

test('a connected mailbox shows no reconnect notice', async () => {
  mount(createFakeInboxSource(imported(fromAda)).source);
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  expect(document.body.textContent).not.toContain('no longer connected');
});

// ---- Folders ---------------------------------------------------------------------

test('a folder lists its own mail under its own name', async () => {
  const sentByMe: Email = {
    ...fromAda,
    id: 'sent-1',
    subject: 'My reply',
    recipients: 'Grace Hopper <grace@example.com>',
  };
  const fake = createFakeInboxSource(imported(fromAda), {
    folders: { sent: [sentByMe] },
  });

  mount(fake.source, { kind: 'folder', folder: 'sent' });
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  expect(document.querySelector('h1')?.textContent).toBe('Sent');
  expect(fake.loadedViews()[0]).toEqual({ kind: 'folder', folder: 'sent' });
  // Sent mail is listed by who it went to, as Gmail does.
  const row = document.querySelector('li a')?.textContent ?? '';
  expect(row).toContain('To: Grace Hopper <grace@example.com>');
  expect(row).not.toContain('Ada Lovelace');
});

test('an empty folder says which one is empty', async () => {
  mount(
    createFakeInboxSource({
      ...imported(fromAda),
      import: { status: 'completed', storedCount: 1, finishedAt: new Date() },
    }).source,
    { kind: 'folder', folder: 'spam' }
  );

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('No emails in Spam.')
  );
});

test("a label lists its own mail under the label's name", async () => {
  const fake = createFakeInboxSource(imported(fromAda), {
    labels: [{ id: 'Label_12', name: 'Receipts', unread: 1 }],
    labelMail: { Label_12: [{ ...fromGrace, subject: 'Your order' }] },
  });

  mount(fake.source, { kind: 'label', id: 'Label_12' });
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  await vi.waitFor(() =>
    expect(document.querySelector('h1')?.textContent).toBe('Receipts')
  );
  expect(fake.loadedViews()[0]).toEqual({ kind: 'label', id: 'Label_12' });
  expect(document.querySelector('li a')?.textContent).toContain('Your order');
});

test('a conversation is one line, with its people and how many messages', async () => {
  const fake = createFakeInboxSource({
    ...imported(),
    conversations: [
      {
        latest: { ...fromAda, subject: 'Re: Notes on the engine' },
        count: 3,
        unread: true,
        starred: false,
        senders: ['Ada Lovelace', 'Charles Babbage'],
      },
    ],
  });

  mount(fake.source);
  await vi.waitFor(() => expect(rows()).toHaveLength(1));

  const row = document.querySelector('li a');
  expect(row?.textContent).toContain('Ada, Charles');
  expect(row?.textContent).toContain('3 messages');
  expect(row?.textContent).toContain('Re: Notes on the engine');
  expect(row?.getAttribute('href')).toBe(`/emails/${fromAda.id}`);
});

// ---- Selecting rows --------------------------------------------------------------

function checkboxes() {
  return [
    ...document.querySelectorAll<HTMLInputElement>('li input[type="checkbox"]'),
  ];
}

const ticked = () => checkboxes().map((box) => box.checked);

test('each row has a named checkbox beside its link, unticked', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);

  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));

  expect(ticked()).toEqual([false, false]);
  expect(checkboxes().map((box) => box.getAttribute('aria-label'))).toEqual([
    'Select Notes on the engine, Ada Lovelace',
    'Select (no subject), grace@example.com',
  ]);
  // In the link, a click on it would open the email.
  expect(document.querySelector('a input')).toBeNull();
});

test('a ticked row stays ticked when the list is refreshed', async () => {
  const fake = createFakeInboxSource(imported(fromAda, fromGrace));
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));

  checkboxes()[1]?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([false, true]));

  // New mail arrives above it.
  fake.nowAnswers(
    imported({ ...fromAda, id: 'email-3' }, { ...fromAda }, { ...fromGrace })
  );
  await vi.waitFor(() => expect(ticked()).toEqual([false, false, true]));

  checkboxes()[2]?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([false, false, false]));
});

test('another folder starts with nothing ticked', async () => {
  const fake = createFakeInboxSource(imported(fromAda), {
    folders: { all_mail: [fromAda, fromGrace] },
  });
  const [view, setView] = createSignal<MailView>({
    kind: 'folder',
    folder: 'inbox',
  });
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => (
      <InboxContext value={fake.source}>
        <InboxView
          view={view()}
          reconnectUrl="/api/auth/google/login"
          composeHref="/compose"
          emailHref={(id) => `/emails/${id}`}
          pollIntervalMs={10}
        />
      </InboxContext>
    ),
    container
  );
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(1));
  checkboxes()[0]?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([true]));

  // The same email is in both.
  setView({ kind: 'folder', folder: 'all_mail' });

  await vi.waitFor(() => expect(ticked()).toEqual([false, false]));
});

function selectAll() {
  return document.querySelector<HTMLInputElement>(
    'input[aria-label="Select all"]'
  );
}

/** The "select all" box: whether it is ticked, and whether it is a dash. */
const all = () => [selectAll()?.checked, selectAll()?.indeterminate];

test('select all ticks every row listed, and unticks them again', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));
  expect(all()).toEqual([false, false]);
  expect(document.body.textContent).not.toContain('selected');

  selectAll()?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([true, true]));
  expect(all()).toEqual([true, false]);
  expect(document.body.textContent).toContain('2 selected');

  selectAll()?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([false, false]));
  expect(all()).toEqual([false, false]);
});

test('select all shows a dash when only some rows are ticked', async () => {
  const fake = createFakeInboxSource(imported(fromAda, fromGrace));
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));

  checkboxes()[0]?.click();
  await vi.waitFor(() => expect(all()).toEqual([false, true]));
  expect(document.body.textContent).toContain('1 selected');

  // From a dash, it clears them, as in Gmail.
  selectAll()?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([false, false]));
  expect(all()).toEqual([false, false]);

  selectAll()?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([true, true]));
  expect(all()).toEqual([true, false]);

  // New mail is not ticked, so not all of them are any more.
  fake.nowAnswers(imported({ ...fromAda, id: 'email-3' }, fromAda, fromGrace));
  await vi.waitFor(() => expect(ticked()).toEqual([false, true, true]));
  expect(all()).toEqual([false, true]);

  // A ticked row that leaves the list is not counted.
  fake.nowAnswers(imported({ ...fromAda, id: 'email-3' }, fromAda));
  await vi.waitFor(() => expect(ticked()).toEqual([false, true]));
  expect(document.body.textContent).toContain('1 selected');
});

// ---- Marking rows ----------------------------------------------------------------

const markButton = (name: string) =>
  [...document.querySelectorAll('button')].find(
    (button) => button.textContent?.trim() === name
  );

/** Whether "Read" and "Unread" can be pressed. */
const offered = () =>
  ['Read', 'Unread'].map((name) => markButton(name)?.disabled === false);

/** Which of the buttons that act on ticked rows are shown. */
const shown = () =>
  ['Read', 'Unread', 'Delete'].filter((name) => markButton(name));

const unreadRows = () => rows().map((row) => row.includes('(unread)'));

test('ticked rows are marked as read, then unticked', async () => {
  const fake = createFakeInboxSource(
    imported(fromAda, fromGrace, { ...fromAda, id: 'email-3' })
  );
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(3));
  // None of them shows until a row is ticked.
  expect(shown()).toEqual([]);

  checkboxes()[0]?.click();
  // Already unread, so that is not offered.
  await vi.waitFor(() => expect(offered()).toEqual([true, false]));
  expect(shown()).toEqual(['Read', 'Unread', 'Delete']);
  expect(markButton('Read')?.getAttribute('aria-label')).toBe('Mark as read');
  markButton('Read')?.click();

  await vi.waitFor(() => expect(unreadRows()).toEqual([false, false, true]));
  await vi.waitFor(() => expect(ticked()).toEqual([false, false, false]));
  expect(shown()).toEqual([]);
});

test('read rows are marked as unread', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));

  checkboxes()[1]?.click();
  await vi.waitFor(() => expect(offered()).toEqual([false, true]));
  markButton('Unread')?.click();

  await vi.waitFor(() => expect(unreadRows()).toEqual([true, true]));
});

test('rows that could not be marked stay ticked, and it says why', async () => {
  const fake = createFakeInboxSource(imported(fromAda, fromGrace));
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));
  fake.disconnect();

  checkboxes()[0]?.click();
  await vi.waitFor(() => expect(offered()).toEqual([true, false]));
  expect(shown()).toEqual(['Read', 'Unread', 'Delete']);
  expect(markButton('Read')?.getAttribute('aria-label')).toBe('Mark as read');
  markButton('Read')?.click();

  await vi.waitFor(() =>
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(
      'Gmail'
    )
  );
  expect(ticked()).toEqual([true, false]);
  expect(unreadRows()).toEqual([true, false]);
  await vi.waitFor(() => expect(offered()).toEqual([true, false]));
});

// ---- The select menu -------------------------------------------------------------

const opener = () =>
  document.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');

const choices = () => [
  ...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
];

const choose = async (name: string) => {
  opener()?.click();
  await vi.waitFor(() => expect(choices()).toHaveLength(5));
  choices()
    .find((choice) => choice.textContent === name)
    ?.click();
  await vi.waitFor(() => expect(choices()).toHaveLength(0));
};

test('the menu ticks only the read or unread rows, or all', async () => {
  mount(
    createFakeInboxSource(
      imported(fromAda, fromGrace, { ...fromAda, id: 'email-3' })
    ).source
  );
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(3));

  await choose('Unread');
  await vi.waitFor(() => expect(ticked()).toEqual([true, false, true]));
  expect(all()).toEqual([false, true]);

  // Only those: what was ticked before is not kept.
  await choose('Read');
  await vi.waitFor(() => expect(ticked()).toEqual([false, true, false]));

  await choose('All');
  await vi.waitFor(() => expect(ticked()).toEqual([true, true, true]));
  expect(all()).toEqual([true, false]);
});

test('the menu works from the keyboard and closes without choosing', async () => {
  mount(createFakeInboxSource(imported(fromAda, fromGrace)).source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));
  const press = (key: string) =>
    document.activeElement?.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })
    );
  const focused = () => document.activeElement?.textContent;

  opener()?.click();
  await vi.waitFor(() => expect(focused()).toBe('All'));
  expect(opener()?.getAttribute('aria-expanded')).toBe('true');
  press('ArrowUp');
  expect(focused()).toBe('Unstarred');
  press('ArrowDown');
  expect(focused()).toBe('All');

  press('Escape');
  await vi.waitFor(() => expect(choices()).toHaveLength(0));
  expect(document.activeElement).toBe(opener());

  // A click anywhere else closes it too.
  opener()?.click();
  await vi.waitFor(() => expect(choices()).toHaveLength(5));
  document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
  await vi.waitFor(() => expect(choices()).toHaveLength(0));
  expect(ticked()).toEqual([false, false]);
});

test('the menu ticks only the starred rows, or only the others', async () => {
  mount(
    createFakeInboxSource({
      ...imported(),
      conversations: [single(fromAda), { ...single(fromGrace), starred: true }],
    }).source
  );
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));

  await choose('Starred');
  await vi.waitFor(() => expect(ticked()).toEqual([false, true]));

  await choose('Unstarred');
  await vi.waitFor(() => expect(ticked()).toEqual([true, false]));
});

// ---- Starring rows ---------------------------------------------------------------

const stars = () => [
  ...document.querySelectorAll<HTMLButtonElement>('li button'),
];

const starNames = () => stars().map((star) => star.getAttribute('aria-label'));

test('a star is put on and taken off without opening the email', async () => {
  const fake = createFakeInboxSource(imported(fromAda, fromGrace));
  const star = vi.spyOn(fake.source, 'star');
  const unstar = vi.spyOn(fake.source, 'unstar');
  mount(fake.source);
  await vi.waitFor(() =>
    expect(starNames()).toEqual([
      'Star Notes on the engine',
      'Star (no subject)',
    ])
  );
  expect(document.querySelector('a button')).toBeNull();

  stars()[0]?.click();
  await vi.waitFor(() =>
    expect(starNames()).toEqual([
      'Unstar Notes on the engine',
      'Star (no subject)',
    ])
  );
  expect(star).toHaveBeenCalledExactlyOnceWith(['email-1']);
  // It is the list's own by now, and nothing was ticked.
  await vi.waitFor(async () => {
    const { conversations } = await fake.source.load(
      { kind: 'folder', folder: 'inbox' },
      10
    );
    expect(conversations[0]?.starred).toBe(true);
  });
  expect(ticked()).toEqual([false, false]);

  stars()[0]?.click();
  await vi.waitFor(() =>
    expect(starNames()[0]).toBe('Star Notes on the engine')
  );
  expect(unstar).toHaveBeenCalledExactlyOnceWith(['email-1']);
});

test('a star shows at once, and goes when Gmail refuses it', async () => {
  const fake = createFakeInboxSource(imported(fromAda));
  let refuse: (error: Error) => void = () => {};
  mount({
    ...fake.source,
    star: () =>
      new Promise((_, reject) => {
        refuse = reject;
      }),
  });
  await vi.waitFor(() => expect(stars()).toHaveLength(1));

  stars()[0]?.click();
  await vi.waitFor(() =>
    expect(starNames()).toEqual(['Unstar Notes on the engine'])
  );

  refuse(new Error('Gmail is busy; try again in a minute'));
  await vi.waitFor(() =>
    expect(starNames()).toEqual(['Star Notes on the engine'])
  );
  await vi.waitFor(() =>
    expect(document.querySelector('[role="alert"]')?.textContent).toBe(
      'Gmail is busy; try again in a minute'
    )
  );
});

// ---- Deleting rows ---------------------------------------------------------------

test('Delete moves the ticked rows to Trash', async () => {
  const fake = createFakeInboxSource(
    imported(fromAda, fromGrace, { ...fromAda, id: 'email-3' })
  );
  const trash = vi.spyOn(fake.source, 'trash');
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(3));

  checkboxes()[0]?.click();
  checkboxes()[2]?.click();
  await vi.waitFor(() => expect(ticked()).toEqual([true, false, true]));
  expect(markButton('Delete')?.title).toBe('Move to Trash');
  markButton('Delete')?.click();

  await vi.waitFor(() => expect(rows()).toHaveLength(1));
  expect(rows()[0]).toContain('grace@example.com');
  expect(trash).toHaveBeenCalledExactlyOnceWith(['email-1', 'email-3']);
  expect(shown()).toEqual([]);
});

test('rows that could not be deleted stay, ticked', async () => {
  const fake = createFakeInboxSource(imported(fromAda, fromGrace));
  mount(fake.source);
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(2));
  fake.disconnect();

  checkboxes()[0]?.click();
  await vi.waitFor(() => expect(markButton('Delete')).toBeDefined());
  markButton('Delete')?.click();

  await vi.waitFor(() =>
    expect(document.querySelector('[role="alert"]')?.textContent).toContain(
      'Gmail'
    )
  );
  expect(ticked()).toEqual([true, false]);
});

test('mail in Trash is not offered Delete', async () => {
  const fake = createFakeInboxSource(imported(), {
    folders: { trash: [fromAda] },
  });
  mount(fake.source, { kind: 'folder', folder: 'trash' });
  await vi.waitFor(() => expect(checkboxes()).toHaveLength(1));

  checkboxes()[0]?.click();

  await vi.waitFor(() => expect(shown()).toEqual(['Read', 'Unread']));
});
