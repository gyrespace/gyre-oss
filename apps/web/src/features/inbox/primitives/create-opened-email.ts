import { type Accessor, createMemo } from 'solid-js';
import type { InboxSource } from '../context/inbox-context';
import {
  EmailNotFoundError,
  MailboxDisconnectedError,
  type OpenedEmail,
} from '../core/email';

/**
 * What opening an email came to. A disconnected mailbox and a missing email
 * are ordinary outcomes with their own screens, not failures.
 */
export type OpenResult =
  | { readonly kind: 'opened'; readonly email: OpenedEmail }
  | { readonly kind: 'disconnected' }
  | { readonly kind: 'not_found' };

/**
 * One email, opened: reactive state with no markup.
 *
 * `result` is not ready until Gmail answers, so read it under a `<Loading>`
 * boundary. It asks again when `id` changes. Anything other than the two
 * expected outcomes reaches the nearest `<Errored>`.
 */
export function createOpenedEmail(source: InboxSource, id: Accessor<string>) {
  const result = createMemo(async (): Promise<OpenResult> => {
    try {
      return { kind: 'opened', email: await source.open(id()) };
    } catch (error) {
      if (error instanceof MailboxDisconnectedError) {
        return { kind: 'disconnected' };
      }

      if (error instanceof EmailNotFoundError) {
        return { kind: 'not_found' };
      }

      throw error;
    }
  });

  return { result };
}
