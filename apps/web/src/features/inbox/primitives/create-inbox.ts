import {
  type Accessor,
  createEffect,
  createMemo,
  createSignal,
  refresh,
} from 'solid-js';
import type { InboxSource } from '../context/inbox-context';
import type { MailView } from '../core/email';

/**
 * How often the inbox is asked for again while new mail can arrive. The
 * server checks Gmail every five seconds while someone asks, so new mail
 * shows within a few seconds of landing in Gmail.
 */
const POLL_INTERVAL_MS = 4000;

/** How many emails are listed at first, and how many more each "show older". */
export const PAGE_SIZE = 100;

/** The most emails the list grows to; the API lists no more at once. */
export const MAX_LISTED = 1000;

/**
 * One folder's or label's mail as reactive state, with no markup. It
 * follows `view`: another one starts again from the first page.
 *
 * `inbox` is not ready until the first load lands, so read it under a
 * `<Loading>` boundary; a failed load reaches the nearest `<Errored>`.
 *
 * While Gmail is connected or an import is running, the inbox is asked for
 * again every `pollIntervalMs`: that is how new mail and import progress
 * reach the page, and asking is what tells the server someone is looking.
 * Asking pauses while the tab is hidden and resumes, at once, when it is
 * shown again. Once nothing can change (Gmail disconnected, no import
 * running), it stops.
 */
export function createInbox(
  source: InboxSource,
  view: Accessor<MailView>,
  pollIntervalMs = POLL_INTERVAL_MS
) {
  // Back to the first page whenever the view changes.
  const [limit, setLimit] = createSignal(() => {
    view();
    return PAGE_SIZE;
  });
  const inbox = createMemo(() => source.load(view(), limit()));

  // A memo, so the effect below runs when the inbox becomes live or stops
  // being live, not on every refreshed answer.
  const live = createMemo(() => {
    const current = inbox();
    return current.mailboxConnected || current.import.status === 'running';
  });

  createEffect(
    () => live(),
    (isLive) => {
      if (!isLive) {
        return;
      }

      let timer: ReturnType<typeof setInterval> | undefined;

      const start = () => {
        timer ??= setInterval(() => refresh(inbox), pollIntervalMs);
      };

      const stop = () => {
        clearInterval(timer);
        timer = undefined;
      };

      const followVisibility = () => {
        if (document.visibilityState === 'hidden') {
          stop();
          return;
        }

        // Back in view: catch up now rather than at the next tick.
        refresh(inbox);
        start();
      };

      if (document.visibilityState !== 'hidden') {
        start();
      }

      document.addEventListener('visibilitychange', followVisibility);

      return () => {
        stop();
        document.removeEventListener('visibilitychange', followVisibility);
      };
    }
  );

  /** Whether older emails can be listed than are shown. */
  const canShowOlder = createMemo(
    () => inbox().hasMore && limit() < MAX_LISTED
  );

  /** List another page of older emails. */
  const showOlder = () => {
    setLimit((current) => Math.min(current + PAGE_SIZE, MAX_LISTED));
  };

  /** Ask for the list again now, after changing something in it. */
  const reload = () => refresh(inbox);

  return { inbox, canShowOlder, showOlder, reload };
}
