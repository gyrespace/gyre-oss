/** An email imported from the person's mailbox. */
export type Email = {
  readonly id: string;
  /** The sender's display name; empty when the message gave only an address. */
  readonly senderName: string;
  readonly senderAddress: string;
  /** The subject line; empty when the message has none. */
  readonly subject: string;
  /** A short plain-text preview of the message. */
  readonly snippet: string;
  readonly receivedAt: Date;
  /** Whether the message was unread when it was imported. */
  readonly unread: boolean;
  /** Who it was sent to; empty when unknown. */
  readonly recipients: string;
};

/** A Gmail folder, by the name the API uses for it. */
export type Folder =
  | 'inbox'
  | 'starred'
  | 'important'
  | 'sent'
  | 'drafts'
  | 'all_mail'
  | 'spam'
  | 'trash'
  | 'social'
  | 'promotions'
  | 'updates'
  | 'forums';

/** Every folder in menu order, with its name and the menu section it is in. */
export const FOLDERS: readonly {
  readonly folder: Folder;
  readonly name: string;
  readonly section: 'folders' | 'categories';
}[] = [
  { folder: 'inbox', name: 'Inbox', section: 'folders' },
  { folder: 'starred', name: 'Starred', section: 'folders' },
  { folder: 'important', name: 'Important', section: 'folders' },
  { folder: 'updates', name: 'Updates', section: 'folders' },
  { folder: 'sent', name: 'Sent', section: 'folders' },
  { folder: 'drafts', name: 'Drafts', section: 'folders' },
  { folder: 'all_mail', name: 'All mail', section: 'folders' },
  { folder: 'spam', name: 'Spam', section: 'folders' },
  { folder: 'trash', name: 'Trash', section: 'folders' },
  { folder: 'social', name: 'Social', section: 'categories' },
  { folder: 'promotions', name: 'Promotions', section: 'categories' },
  { folder: 'forums', name: 'Forums', section: 'categories' },
];

/** The folders' names as the API spells them. */
export const FOLDER_NAMES: readonly Folder[] = FOLDERS.map(
  (entry) => entry.folder
);

/** Whether `value` names a folder. */
export function isFolder(value: string | undefined): value is Folder {
  return FOLDER_NAMES.includes(value as Folder);
}

/** How the menu names a folder. */
export function folderName(folder: Folder): string {
  return FOLDERS.find((entry) => entry.folder === folder)?.name ?? folder;
}

/** What a list of mail shows: a folder, or one of the person's labels. */
export type MailView =
  | { readonly kind: 'folder'; readonly folder: Folder }
  | { readonly kind: 'label'; readonly id: string };

/** A label the person made in Gmail. Read only. */
export type LabelEntry = {
  /** Gmail's id for it: `Label_` and digits. */
  readonly id: string;
  /** Its name; nested labels are written `Parent/Child`. */
  readonly name: string;
  /** How many of its emails are unread. */
  readonly unread: number;
};

/** Whether `value` has the form of a Gmail label id. */
export function isLabelId(value: string | undefined): value is string {
  return value !== undefined && /^Label_[0-9]+$/.test(value);
}

/**
 * How a label shows in the menu: nested labels (`Parent/Child`) by their
 * last part, indented one step per level, as Gmail lists them.
 */
export function labelShape(name: string): { text: string; depth: number } {
  const parts = name.split('/').filter((part) => part.trim() !== '');
  return {
    text: parts.at(-1) ?? name,
    depth: Math.max(parts.length - 1, 0),
  };
}

/** One folder in the menu, with the number Gmail would show beside it. */
export type FolderEntry = {
  readonly folder: Folder;
  /** Unread mail for most folders, every draft for Drafts, none for some. */
  readonly count: number | null;
};

/**
 * Whether a folder's list names who mail was sent to rather than who sent
 * it, as Gmail's Sent and Drafts do.
 */
export function listsRecipients(folder: Folder): boolean {
  return folder === 'sent' || folder === 'drafts';
}

/** Who a sent message or draft went to, for a list. */
export function recipientsLabel(email: Pick<Email, 'recipients'>): string {
  const recipients = email.recipients.trim();
  return recipients ? `To: ${recipients}` : '(no recipients)';
}

/**
 * Where the import stands.
 *
 * The newest mail is imported first, within seconds of sign-in; older mail
 * follows page by page. `running` and `paused` say how far it has come.
 */
export type ImportState =
  | { readonly status: 'never_run' }
  | { readonly status: 'access_not_granted' }
  | {
      /** Older mail is being copied now. */
      readonly status: 'running';
      readonly storedCount: number;
      /** Roughly how many messages the inbox holds, when Gmail says. */
      readonly inboxTotal: number | null;
    }
  | {
      /**
       * Older mail is partly copied and the copy stopped because Gmail is no
       * longer connected. Signing in again carries on where it stopped.
       */
      readonly status: 'paused';
      readonly storedCount: number;
      readonly inboxTotal: number | null;
    }
  | {
      /** The import stopped on errors. Signing in again carries on. */
      readonly status: 'failed';
      readonly storedCount: number;
    }
  | {
      /** Every older message is copied; new mail keeps arriving. */
      readonly status: 'completed';
      readonly storedCount: number;
      readonly finishedAt: Date;
    };

/** What the home page shows: the import's state and the imported emails. */
export type Inbox = {
  /**
   * Whether the mailbox is connected right now, which opening an email,
   * sending one and receiving new mail need. It stays connected for about an
   * hour after sign-in.
   */
  readonly mailboxConnected: boolean;
  readonly import: ImportState;
  /** The conversations with the newest mail, newest first. */
  readonly conversations: readonly Conversation[];
  /** Whether older conversations exist than this holds. */
  readonly hasMore: boolean;
};

/** A conversation as a list shows it: Gmail's thread, by its newest message. */
export type Conversation = {
  /** The newest message shown; opening the conversation goes to it. */
  readonly latest: Email;
  /** How many messages the conversation shows. */
  readonly count: number;
  /** Whether any of them is unread. */
  readonly unread: boolean;
  /** Whether any of them is starred in Gmail. */
  readonly starred: boolean;
  /** Who wrote its messages, oldest first, each once. */
  readonly senders: readonly string[];
};

/** A conversation of one message, not starred. */
export function single(email: Email): Conversation {
  return {
    latest: email,
    count: 1,
    unread: email.unread,
    starred: false,
    senders: [email.senderName.trim() || email.senderAddress],
  };
}

/**
 * Who a conversation is between, as a list line says it: first names, each
 * once, as Gmail does ("Ada, Grace"); the whole name for one person.
 */
export function sendersLabel(
  conversation: Pick<Conversation, 'senders'>
): string {
  const senders = conversation.senders;

  if (senders.length === 0) {
    return 'Unknown sender';
  }

  if (senders.length === 1) {
    return senders[0] ?? 'Unknown sender';
  }

  return senders
    .map((sender) =>
      sender.includes('@') ? sender : (sender.split(/\s+/)[0] ?? sender)
    )
    .join(', ');
}

/** A count as people read it: `12,345`. */
export function countLabel(count: number, locale?: string): string {
  return new Intl.NumberFormat(locale).format(count);
}

/**
 * How far an import has come: `1,200 of about 25,000`, or just the count
 * when the inbox's size is unknown.
 */
export function progressLabel(
  storedCount: number,
  inboxTotal: number | null,
  locale?: string
): string {
  // The total is an estimate taken at the start; new mail can push the
  // count past it, and "1,210 of about 1,200" reads as a mistake.
  if (inboxTotal === null || inboxTotal < storedCount) {
    return countLabel(storedCount, locale);
  }

  return `${countLabel(storedCount, locale)} of about ${countLabel(inboxTotal, locale)}`;
}

/** Who to show an email as being from: the name, or failing that the address. */
export function senderLabel(email: Email): string {
  return (
    email.senderName.trim() || email.senderAddress.trim() || 'Unknown sender'
  );
}

/** The subject to show; messages without one say so. */
export function subjectLabel(email: Pick<Email, 'subject'>): string {
  return email.subject.trim() || '(no subject)';
}

function sameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/**
 * When an email arrived, as briefly as a list allows: the time for today's
 * mail, the day for this year's, and the full date for anything older.
 */
export function receivedLabel(
  receivedAt: Date,
  now: Date,
  locale?: string
): string {
  if (sameDay(receivedAt, now)) {
    return new Intl.DateTimeFormat(locale, { timeStyle: 'short' }).format(
      receivedAt
    );
  }

  if (receivedAt.getFullYear() === now.getFullYear()) {
    return new Intl.DateTimeFormat(locale, {
      month: 'short',
      day: 'numeric',
    }).format(receivedAt);
  }

  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }).format(
    receivedAt
  );
}

/** An email opened for reading: its details and its full text. */
export type OpenedEmail = {
  readonly id: string;
  readonly senderName: string;
  readonly senderAddress: string;
  /** Who the message was addressed to, as its `To` header says. */
  readonly to: string;
  readonly subject: string;
  readonly receivedAt: Date;
  /** Plain text. Show it as text, never as HTML. */
  readonly body: string;
  /**
   * Whether the message also has an HTML version. The API serves it as a
   * sandboxed page of its own, to be shown in a frame; it never arrives
   * here as markup.
   */
  readonly hasHtml: boolean;
};

/** A message someone is writing. */
export type Draft = {
  /** One or more addresses, separated by commas. */
  readonly to: string;
  readonly subject: string;
  readonly body: string;
  /**
   * The id of the email this answers (a reply or a forward), which puts it
   * in that email's conversation. Absent for a new message.
   */
  readonly inReplyTo?: string;
  /**
   * With `inReplyTo`: how that email goes with this one. The server adds
   * it below the text, formatted, with the pictures it shows: quoted in a
   * reply, or forwarded whole, attachments included. Absent: not at all.
   */
  readonly original?: AnswerKind;
};

/** How a message is answered: back to who wrote it, or on to someone else. */
export type AnswerKind = 'reply' | 'forward';

// An address anywhere in a header: `ada@example.com`, with or without a
// name and angle brackets around it.
const ADDRESS_IN_HEADER = /[^\s<>",;()]+@[^\s<>",;()]+/g;

/** Every address in a header such as `To`, each once, in order. */
export function addressesIn(header: string): string[] {
  const seen = new Set<string>();
  const addresses: string[] = [];

  for (const [address] of header.matchAll(ADDRESS_IN_HEADER)) {
    const key = address.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      addresses.push(address);
    }
  }

  return addresses;
}

/** `subject` with `prefix` in front, unless it already starts with one of `already`. */
function prefixed(subject: string, prefix: string, already: RegExp): string {
  const trimmed = subject.trim();
  return already.test(trimmed) ? trimmed : `${prefix} ${trimmed}`.trim();
}

/**
 * A message answering `original`, ready to edit, the way Gmail starts one:
 * nothing written yet, and the original going below it (`original`), added
 * by the server.
 *
 * A reply goes to the sender; when the person is answering a message they
 * sent themselves (`self` is their address), it goes to that message's
 * recipients instead. A forward has no recipient yet. Either is put in the
 * original's conversation.
 */
export function answerDraft(
  kind: AnswerKind,
  original: OpenedEmail,
  self: string | null
): Draft {
  if (kind === 'forward') {
    return {
      to: '',
      subject: prefixed(original.subject, 'Fwd:', /^(fwd?|fw):/i),
      body: '',
      inReplyTo: original.id,
      original: 'forward',
    };
  }

  const me = self?.trim().toLowerCase() ?? '';
  const sender = original.senderAddress.trim();
  const toSelf = me !== '' && sender.toLowerCase() === me;
  const recipients = toSelf
    ? addressesIn(original.to).filter((address) => address.toLowerCase() !== me)
    : [sender];

  return {
    // Back to oneself when one's own message went to no one else.
    to: (recipients.length > 0 ? recipients : [sender]).join(', '),
    subject: prefixed(original.subject, 'Re:', /^re:/i),
    body: '',
    inReplyTo: original.id,
    original: 'reply',
  };
}

/**
 * The mailbox is not connected, so Gmail cannot be reached for this person.
 * Signing in again connects it.
 */
export class MailboxDisconnectedError extends Error {
  override name = 'MailboxDisconnectedError';

  constructor() {
    super('Gmail is not connected.');
  }
}

/** The email does not exist for this person, or is gone from their mailbox. */
export class EmailNotFoundError extends Error {
  override name = 'EmailNotFoundError';

  constructor() {
    super('This email could not be found.');
  }
}

/**
 * What stops `draft` from being sent, or `null` when nothing does.
 *
 * Only what the person can fix before a round trip is checked here. The API
 * validates again and owns the rules for addresses and lengths.
 */
export function draftProblem(draft: Draft): string | null {
  if (draft.to.trim() === '') {
    return 'Add at least one recipient.';
  }

  if (draft.subject.trim() === '' && draft.body.trim() === '') {
    return 'Write a subject or a message before sending.';
  }

  return null;
}

/** The sender as a message header shows it: `Name <address>`, or the address. */
export function senderLine(
  email: Pick<Email, 'senderName' | 'senderAddress'>
): string {
  const name = email.senderName.trim();
  const address = email.senderAddress.trim();

  if (name && address) {
    return `${name} <${address}>`;
  }

  return name || address || 'Unknown sender';
}

/** A run of a line: plain text, or a web address to turn into a link. */
export type TextSegment =
  | { readonly kind: 'text'; readonly text: string }
  | { readonly kind: 'link'; readonly href: string; readonly label: string };

/**
 * A paragraph of a plain-text message: consecutive lines with no blank
 * line between them. `quoted` paragraphs are text the sender was replying
 * to (lines that began with `>`).
 */
export type TextBlock = {
  readonly quoted: boolean;
  readonly lines: readonly (readonly TextSegment[])[];
};

/** Longest web address shown in full; longer ones are cut after the host. */
const MAX_LINK_LABEL_CHARS = 60;

// A web address: `http://` or `https://`, up to whitespace or a character
// that cannot be part of one in running text.
const WEB_ADDRESS = /https?:\/\/[^\s<>"']+/g;

// Punctuation that ends a sentence rather than an address.
const TRAILING_PUNCTUATION = /[.,;:!?)\]]+$/;

/** What to show for a link: the address, or just its host when it is long. */
function linkLabel(href: string): string {
  if (href.length <= MAX_LINK_LABEL_CHARS) {
    return href;
  }

  try {
    return `${new URL(href).host}/…`;
  } catch {
    return `${href.slice(0, MAX_LINK_LABEL_CHARS)}…`;
  }
}

/** Split one line into text and the web addresses in it. */
export function linkify(line: string): TextSegment[] {
  const segments: TextSegment[] = [];
  let position = 0;

  for (const match of line.matchAll(WEB_ADDRESS)) {
    const href = match[0].replace(TRAILING_PUNCTUATION, '');
    const start = match.index;

    if (start > position) {
      segments.push({ kind: 'text', text: line.slice(position, start) });
    }

    segments.push({ kind: 'link', href, label: linkLabel(href) });
    position = start + href.length;
  }

  if (position < line.length) {
    segments.push({ kind: 'text', text: line.slice(position) });
  }

  return segments;
}

/**
 * Lay a plain-text message out as paragraphs.
 *
 * Blank lines separate paragraphs. Quoted lines (`> like this`) become
 * their own paragraphs with the marks removed, so they can be shown set
 * apart. Web addresses become links. Line breaks inside a paragraph are
 * kept: in plain-text mail they often mean something (lists, signatures).
 */
export function textBlocks(body: string): TextBlock[] {
  const blocks: TextBlock[] = [];
  let lines: TextSegment[][] = [];
  let quoted = false;

  const close = () => {
    if (lines.length > 0) {
      blocks.push({ quoted, lines });
      lines = [];
    }
  };

  for (const raw of body.replace(/\r\n?/g, '\n').split('\n')) {
    const isQuoted = /^\s*>/.test(raw);
    const line = isQuoted ? raw.replace(/^(\s*>)+ ?/, '') : raw;

    // A blank line, or switching between quoted and not, ends a paragraph.
    if (line.trim() === '' || isQuoted !== quoted) {
      close();
    }

    quoted = isQuoted;

    if (line.trim() !== '') {
      lines.push(linkify(line.trimEnd()));
    }
  }

  close();

  return blocks;
}
