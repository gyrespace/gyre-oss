import { expect, test } from 'vitest';
import {
  addressesIn,
  answerDraft,
  draftProblem,
  type Email,
  isLabelId,
  labelShape,
  linkify,
  type OpenedEmail,
  progressLabel,
  receivedLabel,
  senderLabel,
  senderLine,
  sendersLabel,
  subjectLabel,
  textBlocks,
} from './email';

const email: Email = {
  id: 'email-1',
  senderName: 'Ada Lovelace',
  senderAddress: 'ada@example.com',
  subject: 'Notes on the engine',
  snippet: 'I have finished the table',
  receivedAt: new Date(2026, 11, 14, 9, 5),
  unread: true,
  recipients: 'me@example.com',
};

test('the sender is shown by name, then address', () => {
  expect(senderLabel(email)).toBe('Ada Lovelace');
  expect(senderLabel({ ...email, senderName: '  ' })).toBe('ada@example.com');
  expect(senderLabel({ ...email, senderName: '', senderAddress: '' })).toBe(
    'Unknown sender'
  );
});

test('a message without a subject says so', () => {
  expect(subjectLabel(email)).toBe('Notes on the engine');
  expect(subjectLabel({ ...email, subject: ' ' })).toBe('(no subject)');
});

test('mail from today shows its time', () => {
  const now = new Date(2026, 11, 14, 18, 0);

  expect(receivedLabel(new Date(2026, 11, 14, 9, 5), now, 'en-US')).toBe(
    '9:05 AM'
  );
});

test('mail from earlier this year shows its day', () => {
  const now = new Date(2026, 11, 14, 18, 0);

  expect(receivedLabel(new Date(2026, 11, 13, 23, 59), now, 'en-US')).toBe(
    'Dec 13'
  );
  expect(receivedLabel(new Date(2026, 0, 2, 8, 0), now, 'en-US')).toBe('Jan 2');
});

test('mail from another year shows the full date', () => {
  const now = new Date(2026, 11, 14, 18, 0);

  expect(receivedLabel(new Date(2025, 11, 14, 9, 5), now, 'en-US')).toBe(
    'Dec 14, 2025'
  );
});

test('a draft needs a recipient', () => {
  expect(draftProblem({ to: '  ', subject: 'Hi', body: 'Hello' })).toBe(
    'Add at least one recipient.'
  );
});

test('a draft needs a subject or some text', () => {
  expect(draftProblem({ to: 'a@example.com', subject: ' ', body: '\n' })).toBe(
    'Write a subject or a message before sending.'
  );
  expect(
    draftProblem({ to: 'a@example.com', subject: 'Just a subject', body: '' })
  ).toBeNull();
  expect(
    draftProblem({ to: 'a@example.com', subject: '', body: 'Just text' })
  ).toBeNull();
});

test('an opened email shows its sender as name and address', () => {
  const opened: OpenedEmail = {
    id: 'email-1',
    senderName: 'Ada Lovelace',
    senderAddress: 'ada@example.com',
    to: 'me@example.com',
    subject: 'Notes',
    receivedAt: new Date(2026, 11, 14, 9, 5),
    body: 'Hello',
    hasHtml: false,
  };

  expect(senderLine(opened)).toBe('Ada Lovelace <ada@example.com>');
  expect(senderLine({ ...opened, senderName: '' })).toBe('ada@example.com');
  expect(senderLine({ ...opened, senderName: '', senderAddress: '' })).toBe(
    'Unknown sender'
  );
});

/** The text of each line of each block, with links shown as `[label]`. */
function shape(body: string) {
  return textBlocks(body).map((block) => ({
    quoted: block.quoted,
    lines: block.lines.map((line) =>
      line
        .map((segment) =>
          segment.kind === 'link' ? `[${segment.label}]` : segment.text
        )
        .join('')
    ),
  }));
}

test('blank lines separate paragraphs and line breaks inside one are kept', () => {
  expect(shape('Hi Ada,\n\nTwo things:\n- one\n- two\n\n\nBye\n')).toEqual([
    { quoted: false, lines: ['Hi Ada,'] },
    { quoted: false, lines: ['Two things:', '- one', '- two'] },
    { quoted: false, lines: ['Bye'] },
  ]);
});

test('quoted lines become their own paragraphs without the marks', () => {
  expect(
    shape('Sounds good.\n> Shall we meet at noon?\n>> Where?\nSee you.')
  ).toEqual([
    { quoted: false, lines: ['Sounds good.'] },
    { quoted: true, lines: ['Shall we meet at noon?', 'Where?'] },
    { quoted: false, lines: ['See you.'] },
  ]);
});

test('windows line endings and an empty message are handled', () => {
  expect(shape('one\r\ntwo\r\n\r\nthree')).toEqual([
    { quoted: false, lines: ['one', 'two'] },
    { quoted: false, lines: ['three'] },
  ]);
  expect(textBlocks('')).toEqual([]);
  expect(textBlocks('  \n\n ')).toEqual([]);
});

test('web addresses become links and the sentence keeps its punctuation', () => {
  expect(linkify('See https://example.com/a?b=1, then reply.')).toEqual([
    { kind: 'text', text: 'See ' },
    {
      kind: 'link',
      href: 'https://example.com/a?b=1',
      label: 'https://example.com/a?b=1',
    },
    { kind: 'text', text: ', then reply.' },
  ]);
});

test('a long address is shown by its host but links to the whole thing', () => {
  const href = `https://click.example.com/track?u=${'x'.repeat(200)}`;

  expect(linkify(href)).toEqual([
    { kind: 'link', href, label: 'click.example.com/…' },
  ]);
});

test('only web addresses become links', () => {
  for (const line of [
    'javascript:alert(1)',
    'mailto:ada@example.com',
    'ftp://example.com/file',
    'www.example.com',
    'data:text/html,<script>alert(1)</script>',
  ]) {
    expect(linkify(line)).toEqual([{ kind: 'text', text: line }]);
  }
});

test('progress counts against the inbox size when it is known', () => {
  expect(progressLabel(1200, 25000, 'en-US')).toBe('1,200 of about 25,000');
});

test('progress is just the count when the inbox size is unknown', () => {
  expect(progressLabel(1200, null, 'en-US')).toBe('1,200');
});

test('progress drops an estimate the count has already passed', () => {
  expect(progressLabel(1210, 1200, 'en-US')).toBe('1,210');
});

// ---- Labels ---------------------------------------------------------------------

test('only Gmail label ids are label ids', () => {
  expect(isLabelId('Label_12')).toBe(true);
  for (const value of [
    'Label_',
    'label_12',
    'INBOX',
    'Label_1x',
    '',
    undefined,
  ]) {
    expect(isLabelId(value)).toBe(false);
  }
});

test('nested labels show by their last part, indented by depth', () => {
  expect(labelShape('Receipts')).toEqual({ text: 'Receipts', depth: 0 });
  expect(labelShape('travel/2027')).toEqual({ text: '2027', depth: 1 });
  expect(labelShape('a/b/c')).toEqual({ text: 'c', depth: 2 });
  expect(labelShape('odd/')).toEqual({ text: 'odd', depth: 0 });
});

// ---- Conversations ----------------------------------------------------------------

test('a conversation names its people by first name, one person in full', () => {
  expect(sendersLabel({ senders: ['Ada Lovelace'] })).toBe('Ada Lovelace');
  expect(sendersLabel({ senders: ['Ada Lovelace', 'Grace Hopper'] })).toBe(
    'Ada, Grace'
  );
  expect(sendersLabel({ senders: ['Ada Lovelace', 'bot@example.com'] })).toBe(
    'Ada, bot@example.com'
  );
  expect(sendersLabel({ senders: [] })).toBe('Unknown sender');
});

// ---- Replying and forwarding --------------------------------------------------

const original: OpenedEmail = {
  id: 'email-7',
  senderName: 'Ada Lovelace',
  senderAddress: 'ada@example.com',
  to: 'Me <me@example.com>, "Babbage, Charles" <charles@example.com>',
  subject: 'Notes on the engine',
  receivedAt: new Date(Date.UTC(2026, 11, 14, 9, 5)),
  body: 'The table is done.\r\n\r\nAda',
  hasHtml: false,
};

test('every address in a header is found once, names and brackets left out', () => {
  expect(addressesIn(original.to)).toEqual([
    'me@example.com',
    'charles@example.com',
  ]);
  expect(addressesIn('a@x.org, A@X.org,b@y.org; nobody')).toEqual([
    'a@x.org',
    'b@y.org',
  ]);
  expect(addressesIn('')).toEqual([]);
});

test('a reply goes to the sender and asks the server to quote the original', () => {
  expect(answerDraft('reply', original, 'me@example.com')).toEqual({
    to: 'ada@example.com',
    subject: 'Re: Notes on the engine',
    // Nothing written yet; the original is not in the text at all.
    body: '',
    inReplyTo: 'email-7',
    original: 'reply',
  });
});

test('a reply to a reply keeps one Re:', () => {
  expect(
    answerDraft('reply', { ...original, subject: 'RE: Notes' }, null).subject
  ).toBe('RE: Notes');
});

test("a reply to one's own message goes to its recipients", () => {
  const mine = { ...original, senderAddress: 'Me@Example.com' };

  expect(answerDraft('reply', mine, 'me@example.com').to).toBe(
    'charles@example.com'
  );
  // Sent only to oneself: back to oneself.
  expect(
    answerDraft('reply', { ...mine, to: 'me@example.com' }, 'me@example.com').to
  ).toBe('Me@Example.com');
});

test('a forward has no recipient yet and asks for the original whole', () => {
  expect(answerDraft('forward', original, 'me@example.com')).toEqual({
    to: '',
    subject: 'Fwd: Notes on the engine',
    body: '',
    inReplyTo: 'email-7',
    original: 'forward',
  });
  expect(
    answerDraft('forward', { ...original, subject: 'Fw: x' }, null).subject
  ).toBe('Fw: x');
});
