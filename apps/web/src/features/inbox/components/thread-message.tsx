import { createSignal, Show } from 'solid-js';
import { type Email, receivedLabel, senderLabel } from '../core/email';
import { OpenMessage } from './open-message';

type ThreadMessageProps = {
  /** The message, as the conversation lists it. */
  email: Email;
  /** Whether it starts open. */
  open: boolean;
  /** Where reconnecting Gmail happens: the sign-in address. */
  reconnectUrl: string;
};

/**
 * A message in a conversation: one line (who and when) until it is
 * opened, then the whole message. Opening fetches it from Gmail.
 */
export function ThreadMessage(props: ThreadMessageProps) {
  // Once open it stays open: a message that started open because it was
  // unread is read by the time the conversation is loaded again.
  const [open, setOpen] = createSignal<boolean>(
    (wasOpen) => wasOpen || props.open
  );

  return (
    <Show
      when={open()}
      fallback={
        <button
          type="button"
          onClick={() => setOpen(true)}
          aria-label={`Open the message from ${senderLabel(props.email)}`}
          class="flex w-full items-baseline gap-3 rounded-xl border border-slate-200 bg-white px-5 py-3 text-left text-sm hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:border-slate-800 dark:bg-slate-900 dark:hover:bg-slate-800/60"
        >
          <span
            class={[
              'w-40 shrink-0 truncate',
              { 'font-semibold': props.email.unread },
            ]}
          >
            {senderLabel(props.email)}
          </span>
          <span class="flex-1" />
          <time
            datetime={props.email.receivedAt.toISOString()}
            class="shrink-0 text-xs text-slate-500 dark:text-slate-400"
          >
            {receivedLabel(props.email.receivedAt, new Date())}
          </time>
        </button>
      }
    >
      <OpenMessage
        id={props.email.id}
        known={props.email}
        reconnectUrl={props.reconnectUrl}
      />
    </Show>
  );
}
