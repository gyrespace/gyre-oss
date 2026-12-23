import { Loading, Show, useContext } from 'solid-js';
import { ComposeForm } from '../components/compose-form';
import { ReconnectNotice } from '../components/reconnect-notice';
import { InboxContext } from '../context/inbox-context';
import { createCompose } from '../primitives/create-compose';
import { createInbox } from '../primitives/create-inbox';

type ComposeViewProps = {
  /** Where reconnecting Gmail happens: the sign-in address. */
  reconnectUrl: string;
  /** The address of the inbox, to go back to. */
  inboxHref: string;
};

/** Write a new message and send it from the person's Gmail. */
export function ComposeView(props: ComposeViewProps) {
  const source = useContext(InboxContext);

  // Whether Gmail is connected is known before anything is typed, so
  // nobody writes a message they then cannot send.
  const { inbox } = createInbox(source, () => ({
    kind: 'folder',
    folder: 'inbox',
  }));
  const compose = createCompose(source);

  // Disconnected on arrival, or found to be when a send was refused.
  const disconnected = () =>
    !inbox().mailboxConnected || compose.outcome()?.kind === 'disconnected';

  const failure = () => {
    const outcome = compose.outcome();
    return outcome?.kind === 'failed' ? outcome.message : null;
  };

  return (
    <section class="mx-auto w-full max-w-2xl px-4 py-6">
      <a
        href={props.inboxHref}
        class="text-sm font-medium text-sky-700 underline underline-offset-4 dark:text-sky-400"
      >
        ← Back to the inbox
      </a>

      <h1 class="mt-4 text-xl font-semibold">New message</h1>

      <div class="mt-4 space-y-3">
        <Loading
          fallback={
            <p class="py-12 text-center text-slate-500 dark:text-slate-400">
              Checking your Gmail connection…
            </p>
          }
        >
          <Show when={disconnected()}>
            <ReconnectNotice
              message="Gmail is not connected, so messages cannot be sent."
              reconnectUrl={props.reconnectUrl}
            />
          </Show>

          <Show when={compose.outcome()?.kind === 'sent'}>
            <p
              role="status"
              class="rounded-md border border-emerald-300 bg-emerald-50 px-3 py-2 text-sm text-emerald-900 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
            >
              Message sent.
            </p>
          </Show>

          {/* The form stays mounted when a send finds Gmail disconnected, so
              what was written is not lost. */}
          <Show when={inbox().mailboxConnected}>
            <ComposeForm
              sending={compose.sending()}
              failure={failure()}
              onSubmit={compose.send}
            />
          </Show>
        </Loading>
      </div>
    </section>
  );
}
