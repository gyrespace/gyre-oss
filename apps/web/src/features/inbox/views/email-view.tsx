import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Loading,
  onSettled,
  Show,
  useContext,
} from 'solid-js';
import { AnswerMessage } from '../components/answer-message';
import { OpenMessage } from '../components/open-message';
import { ThreadMessage } from '../components/thread-message';
import { InboxContext } from '../context/inbox-context';
import { EmailNotFoundError, subjectLabel } from '../core/email';

type EmailViewProps = {
  /** The id of the email opened: the newest of its conversation, usually. */
  id: string;
  /** Where reconnecting Gmail happens: the sign-in address. */
  reconnectUrl: string;
  /** The address of the folder it was opened from, to go back to. */
  inboxHref: string;
  /** That folder's name; "Inbox" when not said. */
  inboxName?: string;
  /**
   * The signed-in person's address, so that replying to their own message
   * goes to its recipients rather than back to them.
   */
  selfAddress?: string | null;
  /**
   * How often, after an answer is sent, the conversation is read again
   * until the answer shows in it. Three seconds when not said.
   */
  refreshEveryMs?: number;
};

/** How many times the conversation is read again after an answer is sent. */
const REFRESHES_AFTER_SENDING = 10;

/**
 * A conversation, opened for reading.
 *
 * The email that was clicked opens at once, as it always did: its header
 * from the list, its text and HTML version fetched from Gmail side by
 * side. Its conversation's other messages, which the database already
 * has, appear around it: one line each, older above and newer below, and
 * any unread ones open. Opening it marks every message it shows as read,
 * in Gmail too. Below them all, Reply and Forward answer the
 * newest message, as in Gmail.
 */
export function EmailView(props: EmailViewProps) {
  const source = useContext(InboxContext);
  const known = () => source.known(props.id);

  // Bumped to read the conversation again.
  const [revision, setRevision] = createSignal(0);

  // The rest of the conversation. A missing email is left for the opened
  // message to report, so this never fails the page.
  const thread = createMemo(async () => {
    revision();
    try {
      return await source.thread(props.id);
    } catch (error) {
      if (error instanceof EmailNotFoundError) {
        return [];
      }
      throw error;
    }
  });

  // Opening a conversation reads all of it, as in Gmail. The messages shown
  // are named one by one, so one that arrives meanwhile stays unread until
  // it is shown too.
  createEffect(
    () =>
      thread()
        .filter((email) => email.unread)
        .map((email) => email.id),
    {
      effect: (unread) => {
        if (unread.length > 0) {
          // Not worth interrupting the reader over: the messages stay unread
          // and are marked the next time the conversation is opened.
          source.markRead(unread).catch(() => {});
        }
      },
      // The page itself reports a conversation that could not be loaded.
      error: () => {},
    }
  );

  const position = () => thread().findIndex((email) => email.id === props.id);
  const earlier = () => {
    const at = position();
    return at < 0 ? [] : thread().slice(0, at);
  };
  const later = () => {
    const at = position();
    return at < 0 ? [] : thread().slice(at + 1);
  };

  // Gmail answers a conversation's newest message. A conversation that
  // could not be found offers nothing to answer.
  const newest = () => thread().at(-1)?.id ?? null;

  // After an answer is sent, Gmail has it at once but this app only once
  // the server has fetched it, within seconds. Ask again every few seconds
  // until the conversation grows, then show it.
  let refreshing: ReturnType<typeof setInterval> | undefined;
  const stopRefreshing = () => {
    clearInterval(refreshing);
    refreshing = undefined;
  };
  onSettled(() => stopRefreshing);

  const refreshAfterSending = () => {
    stopRefreshing();
    const id = props.id;
    const shown = thread().length;
    let tries = 0;

    refreshing = setInterval(async () => {
      tries += 1;
      if (tries >= REFRESHES_AFTER_SENDING) {
        stopRefreshing();
      }

      try {
        const fresh = await source.thread(id);
        if (fresh.length > shown) {
          stopRefreshing();
          setRevision((count) => count + 1);
        }
      } catch {
        // Tried again on the next tick, or given up with the rest.
      }
    }, props.refreshEveryMs ?? 3000);
  };

  const messages = (list: () => ReturnType<typeof earlier>) => (
    <Loading>
      <For each={list()} keyed={(email) => email.id}>
        {(email) => (
          <ThreadMessage
            email={email()}
            open={email().unread}
            reconnectUrl={props.reconnectUrl}
          />
        )}
      </For>
    </Loading>
  );

  return (
    <section class="mx-auto w-full max-w-6xl px-4 py-6 sm:px-6">
      <a
        href={props.inboxHref}
        class="text-sm font-medium text-sky-700 underline underline-offset-4 dark:text-sky-400"
      >
        ← Back to {props.inboxName ?? 'Inbox'}
      </a>

      <h1 class="mt-4 text-xl font-semibold break-words">
        <Show
          when={known()}
          fallback={
            <Loading fallback="…">
              {subjectLabel(
                thread().find((email) => email.id === props.id) ??
                  thread().at(-1) ?? { subject: '' }
              )}
            </Loading>
          }
        >
          {(email) => subjectLabel(email())}
        </Show>
      </h1>

      <div class="mt-4 flex flex-col gap-3">
        {messages(earlier)}

        <OpenMessage
          id={props.id}
          known={known()}
          reconnectUrl={props.reconnectUrl}
        />

        {messages(later)}

        <Loading>
          <Show when={newest()}>
            {(id) => (
              <AnswerMessage
                id={id()}
                selfAddress={props.selfAddress ?? null}
                reconnectUrl={props.reconnectUrl}
                onSent={refreshAfterSending}
              />
            )}
          </Show>
        </Loading>
      </div>
    </section>
  );
}
