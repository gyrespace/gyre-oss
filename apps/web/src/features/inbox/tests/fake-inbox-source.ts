import type { InboxSource } from '../context/inbox-context';
import {
  type Conversation,
  type Draft,
  type Email,
  EmailNotFoundError,
  FOLDER_NAMES,
  type Folder,
  type Inbox,
  type LabelEntry,
  MailboxDisconnectedError,
  type MailView,
  type OpenedEmail,
  single,
} from '../core/email';

type FakeInboxOptions = {
  /** The emails that can be opened, by id. Any other id is not found. */
  openable?: Record<string, OpenedEmail>;
  /** What folders other than the inbox hold; empty when not given. */
  folders?: Partial<Record<Folder, Email[]>>;
  /** The number each folder shows in the menu; none when not given. */
  counts?: Partial<Record<Folder, number>>;
  /** The person's labels; none when not given. */
  labels?: LabelEntry[];
  /** What each label holds, by id. */
  labelMail?: Record<string, Email[]>;
  /** The conversation each email belongs to, by email id, oldest first. */
  threads?: Record<string, Email[]>;
};

/**
 * An in-memory `InboxSource` for tests.
 *
 * It answers `load` with `initial` until `nowAnswers` changes that, so a
 * test decides when a running import ends. Like the API, it lists at most
 * the `limit` asked for and says whether there are more. `disconnect` makes opening and
 * sending fail the way a disconnected mailbox does, and `failNextSend`
 * makes the next send reject with that message, once.
 */
export function createFakeInboxSource(
  initial: Inbox,
  options: FakeInboxOptions = {}
) {
  let answer = initial;
  const limits: number[] = [];
  const loadedViews: MailView[] = [];
  let connected = true;
  let sendFailure: string | null = null;
  const sent: Draft[] = [];
  const markedRead: string[][] = [];

  /** Change the listed conversations, as the API does once Gmail accepts. */
  const change = (
    ids: string[],
    to: (conversation: Conversation) => Conversation
  ) => {
    if (!connected) {
      throw new MailboxDisconnectedError();
    }

    answer = {
      ...answer,
      conversations: answer.conversations.map((conversation) =>
        ids.includes(conversation.latest.id) ? to(conversation) : conversation
      ),
    };
  };

  const setUnread = (ids: string[], unread: boolean) =>
    change(ids, (conversation) => ({
      ...conversation,
      latest: { ...conversation.latest, unread },
      unread,
    }));

  const setStarred = (ids: string[], starred: boolean) =>
    change(ids, (conversation) => ({ ...conversation, starred }));

  const source: InboxSource = {
    async load(view, limit) {
      limits.push(limit);
      loadedViews.push(view);
      // The fake's mail is all in the inbox, unless a test gave a folder or
      // label its own.
      const conversations =
        view.kind === 'label'
          ? (options.labelMail?.[view.id] ?? []).map(single)
          : (options.folders?.[view.folder]?.map(single) ??
            (view.folder === 'inbox' ? answer.conversations : []));
      return {
        ...answer,
        conversations: conversations.slice(0, limit),
        hasMore: conversations.length > limit,
      };
    },

    async labels() {
      return options.labels ?? [];
    },

    async folders() {
      return FOLDER_NAMES.map((folder) => ({
        folder,
        count: options.counts?.[folder] ?? null,
      }));
    },

    async markRead(ids) {
      if (!connected) {
        throw new MailboxDisconnectedError();
      }

      markedRead.push(ids);
    },

    async markConversationsRead(ids) {
      setUnread(ids, false);
    },

    async markUnread(ids) {
      setUnread(ids, true);
    },

    async star(ids) {
      setStarred(ids, true);
    },

    async unstar(ids) {
      setStarred(ids, false);
    },

    async trash(ids) {
      // Found wanting first, as any change is.
      change(ids, (conversation) => conversation);
      answer = {
        ...answer,
        conversations: answer.conversations.filter(
          (conversation) => !ids.includes(conversation.latest.id)
        ),
      };
    },

    known(id) {
      return (
        answer.conversations.find((c) => c.latest.id === id)?.latest ?? null
      );
    },

    async thread(id) {
      const thread = options.threads?.[id];
      if (thread) {
        return thread;
      }
      // Otherwise a conversation of the one email, if there is one.
      const listed = answer.conversations.find((c) => c.latest.id === id);
      const opened = options.openable?.[id];
      if (listed) {
        return [listed.latest];
      }
      if (opened) {
        return [
          { ...opened, snippet: '', unread: false, recipients: opened.to },
        ];
      }
      throw new EmailNotFoundError();
    },

    async open(id) {
      if (!connected) {
        throw new MailboxDisconnectedError();
      }

      const email = options.openable?.[id];

      if (!email) {
        throw new EmailNotFoundError();
      }

      return email;
    },

    async send(draft) {
      if (!connected) {
        throw new MailboxDisconnectedError();
      }

      if (sendFailure !== null) {
        const message = sendFailure;
        sendFailure = null;
        throw new Error(message);
      }

      sent.push(draft);
    },

    htmlUrl(id) {
      return `/fake/emails/${id}/html`;
    },
  };

  return {
    source,
    nowAnswers(next: Inbox) {
      answer = next;
    },
    disconnect() {
      connected = false;
    },
    failNextSend(message: string) {
      sendFailure = message;
    },
    loads() {
      return limits.length;
    },
    /** Every `limit` the inbox was asked with, in order. */
    limits() {
      return limits;
    },
    /** Every view that was loaded, in order. */
    loadedViews() {
      return loadedViews;
    },
    /** The ids of every request to mark emails as read, in order. */
    markedRead() {
      return markedRead;
    },
    sent() {
      return sent;
    },
  };
}
