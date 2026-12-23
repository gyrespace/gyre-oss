import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { InboxContext, type InboxSource } from '../context/inbox-context';
import {
  type Email,
  type Inbox,
  type OpenedEmail,
  single,
} from '../core/email';
import { createFakeInboxSource } from '../tests/fake-inbox-source';
import { EmailView } from './email-view';

const inbox: Inbox = {
  mailboxConnected: true,
  import: { status: 'never_run' },
  conversations: [],
  hasMore: false,
};

const fromAda: OpenedEmail = {
  id: 'email-1',
  senderName: 'Ada Lovelace',
  senderAddress: 'ada@example.com',
  to: 'me@example.com, team@example.com',
  subject: 'Notes on the engine',
  receivedAt: new Date(2026, 11, 14, 9, 5),
  body: 'Dear Charles,\n\nthe table is <b>done</b>.\n<script>alert(1)</script>',
  hasHtml: false,
};

/** The same email, but one that also has an HTML version. */
const formatted: OpenedEmail = {
  ...fromAda,
  id: 'email-2',
  hasHtml: true,
};

function frame() {
  return document.querySelector<HTMLIFrameElement>('iframe');
}

/** Whether the frame is shown: the details said there is an HTML version. */
function frameShown() {
  return document.querySelector('[data-show-frame]') !== null;
}

let dispose: (() => void) | undefined;

// The test DOM would otherwise report every frame as a page it refused to
// load. Frames are allowed here, with navigation inside them switched off,
// so a frame simply stays empty: these tests look at a frame's attributes,
// not its content.
beforeEach(() => {
  const { settings } = (
    window as unknown as {
      happyDOM: {
        settings: {
          enableIframePageLoading: boolean;
          navigation: { disableChildFrameNavigation: boolean };
        };
      };
    }
  ).happyDOM;

  settings.enableIframePageLoading = true;
  settings.navigation.disableChildFrameNavigation = true;
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(source: InboxSource, id: string, selfAddress?: string) {
  const container = document.createElement('div');
  document.body.append(container);

  dispose = render(
    () => (
      <InboxContext value={source}>
        <EmailView
          id={id}
          reconnectUrl="/api/auth/google/login"
          inboxHref="/"
          selfAddress={selfAddress}
          refreshEveryMs={20}
        />
      </InboxContext>
    ),
    container
  );
}

test('an opened email shows who it is from, who it is to, and its text', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  mount(fake.source, 'email-1');

  expect(document.body.textContent).toContain(
    'Fetching the message from Gmail…'
  );
  await vi.waitFor(() =>
    expect(document.querySelector('h1')?.textContent).toBe(
      'Notes on the engine'
    )
  );

  const text = document.body.textContent ?? '';
  expect(text).toContain('Ada Lovelace <ada@example.com>');
  expect(text).toContain('me@example.com, team@example.com');
  expect(text).toContain('Dear Charles,');
});

test('message text is shown as text, never as markup', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  mount(fake.source, 'email-1');
  await vi.waitFor(() =>
    expect(document.querySelector('article')?.textContent).toContain(
      'Dear Charles,'
    )
  );

  const article = document.querySelector('article');
  expect(article?.querySelector('b')).toBeNull();
  expect(article?.querySelector('script')).toBeNull();
  expect(article?.textContent).toContain('<b>done</b>');
  expect(article?.textContent).toContain('<script>alert(1)</script>');
});

test('a message with no text says so', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': { ...fromAda, body: '' } },
  });
  mount(fake.source, 'email-1');

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'This message has no text to show.'
    )
  );
});

test('a disconnected mailbox offers to reconnect instead of the message', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  fake.disconnect();
  mount(fake.source, 'email-1');

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Gmail is not connected, so this message cannot be opened.'
    )
  );

  const link = document.querySelector<HTMLAnchorElement>(
    'a[href="/api/auth/google/login"]'
  );
  expect(link?.textContent).toBe('Reconnect Gmail');
  // Without `target` the client-side router would swallow the navigation.
  expect(link?.getAttribute('target')).toBe('_self');
  // No message, and the frame (whose page would say the same) stays hidden.
  expect(document.body.textContent).not.toContain('Dear Charles,');
  expect(frameShown()).toBe(false);
});

test('an email that is gone says so and still offers the way back', async () => {
  mount(createFakeInboxSource(inbox).source, 'no-such-email');

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'This email could not be found.'
    )
  );
  expect(document.querySelector('a[href="/"]')?.textContent).toContain(
    'Back to Inbox'
  );
});

// ---- Plain-text messages -------------------------------------------------------

test('a plain-text message is laid out as paragraphs with links', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: {
      'email-1': {
        ...fromAda,
        body: 'Hi,\n\nthe draft is at https://example.com/draft.\n\n> When is it due?\nFriday.',
      },
    },
  });
  mount(fake.source, 'email-1');
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Friday.')
  );

  const paragraphs = [...document.querySelectorAll('article p')].map(
    (paragraph) => paragraph.textContent
  );
  expect(paragraphs).toEqual([
    'Hi,',
    'the draft is at https://example.com/draft.',
    'When is it due?',
    'Friday.',
  ]);

  const link = document.querySelector<HTMLAnchorElement>('article a');
  expect(link?.getAttribute('href')).toBe('https://example.com/draft');
  expect(link?.getAttribute('target')).toBe('_blank');
  expect(link?.getAttribute('rel')).toBe('noopener noreferrer');

  // A plain-text message never shows the frame.
  expect(frameShown()).toBe(false);
});

// ---- Messages with an HTML version -----------------------------------------------

test('a message with an HTML version is shown in a sandboxed frame', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-2': formatted },
  });
  mount(fake.source, 'email-2');
  await vi.waitFor(() => expect(frameShown()).toBe(true));

  expect(frame()?.getAttribute('src')).toBe('/fake/emails/email-2/html');

  const sandbox = frame()?.getAttribute('sandbox') ?? '';
  expect(sandbox).not.toBe('');
  expect(sandbox).not.toContain('allow-scripts');
  expect(sandbox).not.toContain('allow-forms');
  expect(sandbox).not.toContain('allow-top-navigation');

  // The header is still the app's own, outside the frame.
  expect(document.querySelector('h1')?.textContent).toBe('Notes on the engine');
  // The text version is not shown alongside.
  expect(document.body.textContent).not.toContain('Dear Charles,');
});

test('images need no permission: the page is loaded once, with nothing to click', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-2': formatted },
  });
  mount(fake.source, 'email-2');
  await vi.waitFor(() => expect(frame()).not.toBeNull());

  // The page loads its images through the API, so there is no "show
  // images" step and no second address with images switched on.
  expect(frame()?.getAttribute('src')).toBe('/fake/emails/email-2/html');
  expect(document.querySelectorAll('article button')).toHaveLength(0);
  expect(document.body.textContent).not.toContain('Images in this message');
});

// ---- Speed: nothing waits that need not ---------------------------------------

test('the header shows at once from the inbox list, before Gmail answers', () => {
  const fake = createFakeInboxSource(
    {
      ...inbox,
      conversations: [
        single({
          ...formatted,
          snippet: 'Dear Charles',
          unread: true,
          recipients: 'me@example.com',
        }),
      ],
    },
    { openable: { 'email-2': formatted } }
  );

  mount(fake.source, 'email-2');

  // Synchronously, before any answer.
  expect(document.querySelector('h1')?.textContent).toBe('Notes on the engine');
  expect(document.body.textContent).toContain('Ada Lovelace <ada@example.com>');
  expect(document.body.textContent).toContain(
    'Fetching the message from Gmail…'
  );
});

test('the HTML version starts loading at once, beside the details', () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-2': formatted },
  });

  mount(fake.source, 'email-2');

  // The frame is in the page, loading, before the details have answered;
  // it is only revealed once they say there is an HTML version.
  expect(frame()?.getAttribute('src')).toBe('/fake/emails/email-2/html');
  expect(frameShown()).toBe(false);
});

test('opened from a link, the subject comes from the stored conversation', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });

  mount(fake.source, 'email-1');

  await vi.waitFor(() =>
    expect(document.querySelector('h1')?.textContent).toBe(
      'Notes on the engine'
    )
  );
  // Once, not twice.
  expect(document.querySelectorAll('h1')).toHaveLength(1);
});

// ---- Conversations ---------------------------------------------------------------

const asListed = (email: OpenedEmail, unread = false): Email => ({
  id: email.id,
  senderName: email.senderName,
  senderAddress: email.senderAddress,
  subject: email.subject,
  snippet: `Preview from ${email.senderName}`,
  receivedAt: email.receivedAt,
  unread,
  recipients: email.to,
});

test('a conversation shows its other messages around the opened one', async () => {
  const first = { ...fromAda, id: 'm-1', senderName: 'Charles Babbage' };
  const second = { ...fromAda, id: 'm-2', senderName: 'Ada Lovelace' };
  const fake = createFakeInboxSource(inbox, {
    openable: { 'm-1': first, 'm-2': second },
    threads: { 'm-2': [asListed(first), asListed(second)] },
  });

  mount(fake.source, 'm-2');

  // The older message: one line, closed, above the opened one.
  const opener = await vi.waitFor(() => {
    const button = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Open the message from Charles Babbage"]'
    );
    expect(button).not.toBeNull();
    return button;
  });
  expect(opener?.textContent).not.toContain('Preview from Charles Babbage');
  // The opened one is open, once.
  await vi.waitFor(() =>
    expect(document.querySelectorAll('article')).toHaveLength(1)
  );

  // Opening the older one fetches and shows it too.
  opener?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  await vi.waitFor(() =>
    expect(document.querySelectorAll('article')).toHaveLength(2)
  );
});

test('unread messages in a conversation start open', async () => {
  const first = { ...fromAda, id: 'm-1', senderName: 'Charles Babbage' };
  const second = { ...fromAda, id: 'm-2' };
  const fake = createFakeInboxSource(inbox, {
    openable: { 'm-1': first, 'm-2': second },
    threads: { 'm-2': [asListed(first, true), asListed(second)] },
  });

  mount(fake.source, 'm-2');

  await vi.waitFor(() =>
    expect(document.querySelectorAll('article')).toHaveLength(2)
  );
  expect(
    document.querySelector('button[aria-label^="Open the message"]')
  ).toBeNull();
});

test('opening a conversation marks every unread message in it as read', async () => {
  const first = { ...fromAda, id: 'm-1' };
  const second = { ...fromAda, id: 'm-2' };
  const third = { ...fromAda, id: 'm-3' };
  const fake = createFakeInboxSource(inbox, {
    openable: { 'm-1': first, 'm-2': second, 'm-3': third },
    threads: {
      'm-3': [asListed(first), asListed(second, true), asListed(third, true)],
    },
  });

  mount(fake.source, 'm-3');

  // In one request, without the message that was read already.
  await vi.waitFor(() => expect(fake.markedRead()).toEqual([['m-2', 'm-3']]));
});

test('a conversation that is read already is not marked again', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
    threads: { 'email-1': [asListed(fromAda)] },
  });

  await opened(fake.source);

  expect(fake.markedRead()).toEqual([]);
});

test('a conversation that cannot be marked as read still shows', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
    threads: { 'email-1': [asListed(fromAda, true)] },
  });
  const markRead = vi.fn(() => Promise.reject(new Error('Gmail is busy')));

  await opened({ ...fake.source, markRead });

  expect(markRead).toHaveBeenCalledTimes(1);
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Dear Charles,')
  );
  expect(document.body.textContent).not.toContain('Gmail is busy');
});

test('a message opened as unread stays open once it is read', async () => {
  const first = { ...fromAda, id: 'm-1', senderName: 'Charles Babbage' };
  const second = { ...fromAda, id: 'm-2' };
  const reply = { ...fromAda, id: 'm-3', senderName: 'Me' };
  const threads: Record<string, Email[]> = {
    'm-2': [asListed(first, true), asListed(second)],
  };
  const fake = createFakeInboxSource(inbox, {
    openable: { 'm-1': first, 'm-2': second, 'm-3': reply },
    threads,
  });
  await opened(fake.source, 'm-2');
  expect(document.querySelectorAll('article')).toHaveLength(2);

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  button('Send')?.click();
  await vi.waitFor(() => expect(fake.sent()).toHaveLength(1));
  // Loaded again with the reply, the first message is read by now.
  threads['m-2'] = [asListed(first), asListed(second), asListed(reply)];

  await vi.waitFor(() =>
    expect(
      document.querySelector('button[aria-label="Open the message from Me"]')
    ).not.toBeNull()
  );
  expect(document.querySelectorAll('article')).toHaveLength(2);
});

test('the subject is said once for the whole conversation', async () => {
  const first = { ...fromAda, id: 'm-1' };
  const second = { ...fromAda, id: 'm-2' };
  const fake = createFakeInboxSource(inbox, {
    openable: { 'm-1': first, 'm-2': second },
    threads: { 'm-2': [asListed(first, true), asListed(second)] },
  });

  mount(fake.source, 'm-2');
  await vi.waitFor(() =>
    expect(document.querySelectorAll('article')).toHaveLength(2)
  );

  expect(document.querySelectorAll('h1')).toHaveLength(1);
  expect(document.querySelector('h1')?.textContent).toBe('Notes on the engine');
});

// ---- Reply and forward -------------------------------------------------------------

function button(name: string) {
  return [...document.querySelectorAll('button')].find(
    (candidate) => candidate.textContent?.trim() === name
  );
}

function field<T extends HTMLElement>(name: string) {
  return document.querySelector<T>(`[name="${name}"]`);
}

async function opened(source: InboxSource, id = 'email-1') {
  mount(source, id, 'me@example.com');
  await vi.waitFor(() => expect(button('Reply')).toBeDefined());
}

test('a conversation ends with Reply and Forward', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  await opened(fake.source);

  expect(button('Forward')).toBeDefined();
  // Nothing is written until one is chosen.
  expect(document.querySelector('form')).toBeNull();
});

test('Reply opens a form addressed to the sender and sends a quoting reply in the conversation', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  await opened(fake.source);

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());

  expect(document.querySelector('section[aria-label="Reply"]')).not.toBeNull();
  expect(field<HTMLInputElement>('to')?.value).toBe('ada@example.com');
  expect(field<HTMLInputElement>('subject')?.value).toBe(
    'Re: Notes on the engine'
  );
  // The text starts empty; the original is folded away, as in Gmail.
  const body = field<HTMLTextAreaElement>('body');
  expect(body?.value).toBe('');
  expect(document.querySelector('form')?.textContent).not.toContain(
    'Dear Charles,'
  );

  if (body) {
    body.value = 'Thank you!';
    body.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }
  // Typing and sending are separate tasks in a browser; here they are one.
  flush();
  button('Send')?.click();

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Message sent.')
  );
  // Only what was written: the server quotes the original below it.
  expect(fake.sent()).toEqual([
    {
      to: 'ada@example.com',
      subject: 'Re: Notes on the engine',
      body: 'Thank you!',
      inReplyTo: 'email-1',
      original: 'reply',
    },
  ]);
  // The form closes and the buttons come back.
  expect(document.querySelector('form')).toBeNull();
  expect(button('Reply')).toBeDefined();
});

test('Forward opens a form with no recipient that carries the message', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  await opened(fake.source);

  button('Forward')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());

  expect(field<HTMLInputElement>('to')?.value).toBe('');
  expect(field<HTMLInputElement>('subject')?.value).toBe(
    'Fwd: Notes on the engine'
  );
  expect(field<HTMLTextAreaElement>('body')?.value).toBe('');
  // The original shows below, as text, and is not part of what is typed.
  const form = document.querySelector('form');
  expect(form?.textContent).toContain('---------- Forwarded message ---------');
  expect(form?.textContent).toContain('Ada Lovelace <ada@example.com>');
  expect(form?.textContent).toContain('the table is <b>done</b>.');
  expect(form?.querySelector('b')).toBeNull();
  expect(form?.textContent).toContain(
    'Sent with its pictures and attachments.'
  );
  expect(
    document.querySelector('button[aria-label="Show trimmed content"]')
  ).toBeNull();

  // Without a recipient nothing is sent.
  button('Send')?.click();
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Add at least one recipient.')
  );
  expect(fake.sent()).toHaveLength(0);

  const to = field<HTMLInputElement>('to');
  const body = field<HTMLTextAreaElement>('body');
  if (to && body) {
    to.value = 'grace@example.com';
    to.dispatchEvent(new InputEvent('input', { bubbles: true }));
    body.value = 'Have a look.';
    body.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }
  flush();
  button('Send')?.click();

  await vi.waitFor(() => expect(fake.sent()).toHaveLength(1));
  expect(fake.sent()[0]).toEqual({
    to: 'grace@example.com',
    subject: 'Fwd: Notes on the engine',
    body: 'Have a look.',
    inReplyTo: 'email-1',
    original: 'forward',
  });
});

test('a forwarded message with an HTML version shows in the sandboxed frame', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-2': formatted },
  });
  await opened(fake.source, 'email-2');

  button('Forward')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());

  const preview = document.querySelector<HTMLIFrameElement>('form iframe');
  expect(preview?.getAttribute('src')).toBe('/fake/emails/email-2/html');
  const sandbox = preview?.getAttribute('sandbox') ?? '';
  expect(sandbox).not.toContain('allow-scripts');
  expect(sandbox).not.toContain('allow-forms');
});

test('Discard closes the form without sending', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  await opened(fake.source);

  button('Reply')?.click();
  await vi.waitFor(() => expect(button('Discard')).toBeDefined());
  button('Discard')?.click();

  await vi.waitFor(() => expect(document.querySelector('form')).toBeNull());
  expect(button('Reply')).toBeDefined();
  expect(fake.sent()).toHaveLength(0);
});

test('the answer goes to the newest message of the conversation', async () => {
  const older: Email = {
    ...fromAda,
    id: 'email-0',
    snippet: '',
    unread: false,
    recipients: fromAda.to,
  };
  const newer: Email = {
    ...older,
    id: 'email-9',
    senderName: 'Charles Babbage',
    senderAddress: 'charles@example.com',
  };
  const fake = createFakeInboxSource(inbox, {
    openable: {
      'email-0': { ...fromAda, id: 'email-0' },
      'email-9': {
        ...fromAda,
        id: 'email-9',
        senderName: 'Charles Babbage',
        senderAddress: 'charles@example.com',
      },
    },
    threads: { 'email-0': [older, newer] },
  });
  await opened(fake.source, 'email-0');

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());

  expect(field<HTMLInputElement>('to')?.value).toBe('charles@example.com');
  button('Send')?.click();
  await vi.waitFor(() => expect(fake.sent()).toHaveLength(1));
  expect(fake.sent()[0]?.inReplyTo).toBe('email-9');
});

test('a failed send keeps what was written and says why', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda },
  });
  await opened(fake.source);
  fake.failNextSend('Gmail could not be reached; try again');

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  button('Send')?.click();

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'Gmail could not be reached; try again'
    )
  );
  expect(field<HTMLInputElement>('to')?.value).toBe('ada@example.com');
  expect(document.body.textContent).not.toContain('Message sent.');
});

test('the quoted original unfolds below the text, formatted, and stays out of it', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-1': fromAda, 'email-2': formatted },
  });
  await opened(fake.source);

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  const unfold = () =>
    document.querySelector<HTMLButtonElement>(
      'button[aria-label="Show trimmed content"]'
    );
  expect(unfold()?.getAttribute('aria-expanded')).toBe('false');
  unfold()?.click();

  await vi.waitFor(() =>
    expect(document.querySelector('form blockquote')).not.toBeNull()
  );
  const form = document.querySelector('form');
  expect(form?.textContent).toContain('Ada Lovelace <ada@example.com> wrote:');
  // A plain-text original is shown as text: its markup stays text.
  expect(form?.querySelector('blockquote')?.textContent).toContain(
    'the table is <b>done</b>.'
  );
  expect(form?.querySelector('blockquote b')).toBeNull();
  expect(form?.textContent).toContain(
    'Quoted below your reply, with its pictures.'
  );
  // Not part of what is typed.
  expect(field<HTMLTextAreaElement>('body')?.value).toBe('');

  // Folded again.
  document
    .querySelector<HTMLButtonElement>(
      'button[aria-label="Hide trimmed content"]'
    )
    ?.click();
  await vi.waitFor(() =>
    expect(document.querySelector('form blockquote')).toBeNull()
  );
});

test('a quoted original with an HTML version shows in the sandboxed frame', async () => {
  const fake = createFakeInboxSource(inbox, {
    openable: { 'email-2': formatted },
  });
  await opened(fake.source, 'email-2');

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  document
    .querySelector<HTMLButtonElement>(
      'button[aria-label="Show trimmed content"]'
    )
    ?.click();

  await vi.waitFor(() =>
    expect(document.querySelector('form blockquote iframe')).not.toBeNull()
  );
  const preview = document.querySelector('form blockquote iframe');
  expect(preview?.getAttribute('src')).toBe('/fake/emails/email-2/html');
  expect(preview?.getAttribute('sandbox') ?? '').not.toContain('allow-scripts');
});

test('a sent reply shows in the conversation once the server has it', async () => {
  const asListed: Email = {
    ...fromAda,
    snippet: '',
    unread: false,
    recipients: fromAda.to,
  };
  const threads: Record<string, Email[]> = { 'email-1': [asListed] };
  const fake = createFakeInboxSource(inbox, {
    openable: {
      'email-1': fromAda,
      'reply-1': {
        ...fromAda,
        id: 'reply-1',
        senderName: 'Me',
        senderAddress: 'me@example.com',
        to: 'ada@example.com',
        subject: 'Re: Notes on the engine',
      },
    },
    threads,
  });
  await opened(fake.source);

  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  const body = field<HTMLTextAreaElement>('body');
  if (body) {
    body.value = 'Thank you!';
    body.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }
  flush();
  button('Send')?.click();
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Message sent.')
  );

  // The server fetches the sent reply from Gmail a moment later.
  threads['email-1'] = [
    asListed,
    {
      ...asListed,
      id: 'reply-1',
      senderName: 'Me',
      senderAddress: 'me@example.com',
      receivedAt: new Date(2026, 11, 14, 10, 0),
    },
  ];

  await vi.waitFor(() =>
    expect(
      document.querySelector('button[aria-label="Open the message from Me"]')
    ).not.toBeNull()
  );
  // Reply now answers the newest message: one's own, so its recipients.
  button('Reply')?.click();
  await vi.waitFor(() => expect(document.querySelector('form')).not.toBeNull());
  expect(field<HTMLInputElement>('to')?.value).toBe('ada@example.com');
  expect(field<HTMLInputElement>('subject')?.value).toBe(
    'Re: Notes on the engine'
  );
});
