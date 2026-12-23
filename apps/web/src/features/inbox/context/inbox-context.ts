import { createContext } from 'solid-js';
import type {
  Draft,
  Email,
  FolderEntry,
  Inbox,
  LabelEntry,
  MailView,
  OpenedEmail,
} from '../core/email';

/**
 * What the inbox feature needs from the outside world.
 *
 * `queries/api-inbox-source.ts` implements it against the API; tests pass an
 * in-memory fake. Every method rejects with an `Error` whose message can be
 * shown to the person. Two rejections have their own classes because the
 * pages react to them: `MailboxDisconnectedError` and `EmailNotFoundError`.
 */
export type InboxSource = {
  /**
   * Up to `limit` of the newest imported emails in `view` (a folder or one
   * of the person's labels), newest first, and the state of the import.
   * Asking also tells the server someone is looking, which keeps it
   * fetching new mail.
   */
  load(view: MailView, limit: number): Promise<Inbox>;
  /** Every folder in menu order, with the number to show beside each. */
  folders(): Promise<FolderEntry[]>;
  /** The labels the person made in Gmail, by name. Read only. */
  labels(): Promise<LabelEntry[]>;
  /**
   * Every message in the conversation the email `id` belongs to, oldest
   * first, as stored: no text. Rejects with `EmailNotFoundError` for an
   * email that is not the person's.
   */
  thread(id: string): Promise<Email[]>;
  /**
   * Mark these emails as read, in Gmail and here. The list and the folder
   * counts say so the next time they are asked for.
   */
  markRead(ids: string[]): Promise<void>;
  /**
   * Mark every message of the conversations these emails stand for in a
   * list as read, in Gmail and here.
   */
  markConversationsRead(ids: string[]): Promise<void>;
  /**
   * Mark these emails as unread, in Gmail and here. One unread message
   * makes its conversation unread.
   */
  markUnread(ids: string[]): Promise<void>;
  /**
   * Star these emails, in Gmail and here. One starred message makes its
   * conversation starred.
   */
  star(ids: string[]): Promise<void>;
  /**
   * Take the star off every message of the conversations these emails stand
   * for in a list, in Gmail and here.
   */
  unstar(ids: string[]): Promise<void>;
  /**
   * Move the conversations these emails stand for in a list to Trash, in
   * Gmail and here. Nothing is deleted for good.
   */
  trash(ids: string[]): Promise<void>;
  /** One email with its full text, fetched from Gmail now. */
  open(id: string): Promise<OpenedEmail>;
  /**
   * What the inbox list last said about this email, if it has been listed
   * on this page load: enough to draw its header while the rest is
   * fetched. `null` otherwise.
   */
  known(id: string): Email | null;
  /**
   * Send a message from the person's Gmail: a new one, or, when the draft
   * names `inReplyTo`, an answer in that email's conversation.
   */
  send(draft: Draft): Promise<void>;
  /**
   * The address of the page that shows an email's HTML version, to be put
   * in a frame. The page loads the email's images through the API, so the
   * browser never contacts the sender's servers.
   */
  htmlUrl(id: string): string;
};

export const InboxContext = createContext<InboxSource>();
