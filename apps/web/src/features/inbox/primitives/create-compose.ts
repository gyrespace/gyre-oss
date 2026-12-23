import { action, createOptimistic, createSignal } from 'solid-js';
import type { InboxSource } from '../context/inbox-context';
import { type Draft, MailboxDisconnectedError } from '../core/email';

/** How the latest attempt to send ended. */
export type SendOutcome =
  | { readonly kind: 'sent' }
  | { readonly kind: 'failed'; readonly message: string }
  | { readonly kind: 'disconnected' };

/**
 * Sending a message: reactive state with no markup.
 *
 * `send` never rejects: it resolves `true` when Gmail accepted the message
 * and otherwise records why in `outcome`.
 */
export function createCompose(source: InboxSource) {
  // True only while `send` runs: optimistic writes revert when it settles.
  const [sending, setSending] = createOptimistic(false);

  // How the most recent send ended, until the next one starts.
  const [outcome, setOutcome] = createSignal<SendOutcome | null>(null);

  const send = action(async function* (draft: Draft) {
    setSending(true);
    setOutcome(null);

    let result: SendOutcome = { kind: 'sent' };

    try {
      await source.send(draft);
    } catch (error) {
      if (error instanceof MailboxDisconnectedError) {
        result = { kind: 'disconnected' };
      } else {
        result = {
          kind: 'failed',
          message:
            error instanceof Error ? error.message : 'Something went wrong.',
        };
      }
    }

    // `yield` re-enters the action's transaction after an await.
    yield;
    setOutcome(result);
    return result.kind === 'sent';
  });

  return { sending, outcome, send };
}
