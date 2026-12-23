import { toApiError } from '@app/lib/service-clients/api-service/api-error';
import {
  type EmailDetailResponse,
  type EmailResponse,
  getEmail,
  getFolders,
  getInbox,
  getLabels,
  getThread,
  type ImportResponse,
  type InboxResponse,
  markEmailsRead,
  markUnread,
  sendEmail,
  star,
  trash,
  unstar,
} from '@app/lib/service-clients/api-service/generated';
import type { InboxSource } from '../context/inbox-context';
import {
  type Email,
  EmailNotFoundError,
  type ImportState,
  type Inbox,
  MailboxDisconnectedError,
  type OpenedEmail,
} from '../core/email';

function decodeEmail(wire: EmailResponse): Email {
  return {
    id: wire.id,
    senderName: wire.sender_name,
    senderAddress: wire.sender_address,
    subject: wire.subject,
    snippet: wire.snippet,
    receivedAt: new Date(wire.received_at),
    unread: wire.unread,
    recipients: wire.recipients,
  };
}

function decodeImport(wire: ImportResponse): ImportState {
  const storedCount = wire.stored_count;
  const inboxTotal = wire.inbox_total ?? null;

  switch (wire.status) {
    case 'never_run':
    case 'access_not_granted':
      return { status: wire.status };
    case 'running':
    case 'paused':
      return { status: wire.status, storedCount, inboxTotal };
    case 'failed':
      return { status: 'failed', storedCount };
    case 'completed':
      return {
        status: 'completed',
        storedCount,
        // The API always sends this for a completed import; the fallback
        // only keeps a malformed answer from breaking the page.
        finishedAt: new Date(wire.finished_at ?? Date.now()),
      };
  }
}

/** Translate the API's wire shape into the feature's vocabulary. */
export function decodeInbox(wire: InboxResponse): Inbox {
  return {
    mailboxConnected: wire.mailbox_connected,
    import: decodeImport(wire.import),
    conversations: wire.conversations.map((conversation) => ({
      latest: decodeEmail(conversation.latest),
      count: conversation.count,
      unread: conversation.unread,
      starred: conversation.starred,
      senders: conversation.senders,
    })),
    hasMore: wire.has_more,
  };
}

export function decodeOpenedEmail(wire: EmailDetailResponse): OpenedEmail {
  return {
    id: wire.id,
    senderName: wire.sender_name,
    senderAddress: wire.sender_address,
    to: wire.to,
    subject: wire.subject,
    receivedAt: new Date(wire.received_at),
    body: wire.body,
    hasHtml: wire.has_html,
  };
}

/**
 * The error a failed Gmail-backed call means. The API answers 409 when the
 * mailbox is not connected, and the pages offer to reconnect on that.
 */
function mailError(status: number | undefined, error: unknown): Error {
  if (status === 409) {
    return new MailboxDisconnectedError();
  }

  return toApiError(error);
}

/**
 * The emails the inbox list has shown on this page load, by id. Opening one
 * draws its header from here while Gmail is asked for the rest. Only what
 * the list already showed; it goes with the page.
 */
const listed = new Map<string, Email>();

/** The inbox source the running app uses: the HTTP API. */
export const apiInboxSource: InboxSource = {
  async load(view, limit) {
    const query =
      view.kind === 'folder'
        ? { folder: view.folder, limit }
        : { label: view.id, limit };
    const { data, error } = await getInbox({ query });

    if (data === undefined) {
      throw toApiError(error);
    }

    const inbox = decodeInbox(data);

    for (const conversation of inbox.conversations) {
      listed.set(conversation.latest.id, conversation.latest);
    }

    return inbox;
  },

  async folders() {
    const { data, error } = await getFolders();

    if (data === undefined) {
      throw toApiError(error);
    }

    return data.map((entry) => ({
      folder: entry.folder,
      count: entry.count ?? null,
    }));
  },

  async labels() {
    const { data, error } = await getLabels();

    if (data === undefined) {
      throw toApiError(error);
    }

    return data.map((label) => ({
      id: label.id,
      name: label.name,
      unread: label.unread,
    }));
  },

  async thread(id) {
    const { data, error, response } = await getThread({ path: { id } });

    if (data === undefined) {
      if (response?.status === 404 || response?.status === 400) {
        throw new EmailNotFoundError();
      }

      throw toApiError(error);
    }

    const messages = data.messages.map(decodeEmail);

    // Opening one of them draws its header from here too.
    for (const message of messages) {
      listed.set(message.id, message);
    }

    return messages;
  },

  async markRead(ids) {
    const { error, response } = await markEmailsRead({ body: { ids } });

    // No body on success, so success is read from the status.
    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  async markConversationsRead(ids) {
    const { error, response } = await markEmailsRead({
      body: { ids, conversations: true },
    });

    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  async markUnread(ids) {
    const { error, response } = await markUnread({ body: { ids } });

    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  async star(ids) {
    const { error, response } = await star({ body: { ids } });

    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  async unstar(ids) {
    const { error, response } = await unstar({ body: { ids } });

    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  async trash(ids) {
    const { error, response } = await trash({ body: { ids } });

    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  known(id) {
    return listed.get(id) ?? null;
  },

  async open(id) {
    const { data, error, response } = await getEmail({ path: { id } });

    if (data === undefined) {
      // 400 is an id that is not an id at all: as absent as any other.
      if (response?.status === 404 || response?.status === 400) {
        throw new EmailNotFoundError();
      }

      throw mailError(response?.status, error);
    }

    return decodeOpenedEmail(data);
  },

  async send(draft) {
    const { error, response } = await sendEmail({
      body: {
        to: draft.to,
        subject: draft.subject,
        body: draft.body,
        in_reply_to: draft.inReplyTo ?? null,
        forward: draft.original === 'forward',
        quote: draft.original === 'reply',
      },
    });

    // A successful send has no body, so success is read from the status.
    if (!response?.ok) {
      throw mailError(response?.status, error);
    }
  },

  // A page for a frame to load, not something to fetch, so it is an
  // address rather than a call through the generated client.
  htmlUrl(id) {
    return `/api/emails/${encodeURIComponent(id)}/html`;
  },
};
