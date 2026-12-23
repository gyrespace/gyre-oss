import { Loading, Match, Show, Switch, useContext } from 'solid-js';
import { InboxContext } from '../context/inbox-context';
import type { Email } from '../core/email';
import { createOpenedEmail } from '../primitives/create-opened-email';
import { EmailDetails, EmailFrameSlot, EmailHeading } from './email-message';
import { ReconnectNotice } from './reconnect-notice';

type OpenMessageProps = {
  /** The message to show. */
  id: string;
  /** What the list already says about it, to draw its header at once. */
  known: Email | null;
  /** Where reconnecting Gmail happens: the sign-in address. */
  reconnectUrl: string;
};

/**
 * One message of a conversation, opened: who it is from and when (at once,
 * from the list), then who it was to and its text, fetched from Gmail.
 *
 * The details and the HTML version are fetched side by side: the frame is
 * in the page from the start and shown once the details say there is an
 * HTML version.
 */
export function OpenMessage(props: OpenMessageProps) {
  const source = useContext(InboxContext);
  const { result } = createOpenedEmail(source, () => props.id);

  // Narrow the result to the opened email, or `false` for the other outcomes.
  const opened = () => {
    const outcome = result();
    return outcome.kind === 'opened' && outcome.email;
  };

  return (
    <article class="group relative rounded-xl border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-800 dark:bg-slate-900">
      <Show when={props.known}>
        {(email) => <EmailHeading email={email()} />}
      </Show>

      <Loading
        fallback={
          <p class="py-12 text-center text-slate-500 dark:text-slate-400">
            Fetching the message from Gmail…
          </p>
        }
      >
        <Switch>
          <Match when={opened()}>
            {(email) => (
              <>
                {/* Opened from a link, without the list: the header waits
                    for Gmail too. */}
                <Show when={!props.known}>
                  <EmailHeading email={email()} />
                </Show>
                <EmailDetails email={email()} />
              </>
            )}
          </Match>

          <Match when={result().kind === 'disconnected'}>
            <div class="mt-4">
              <ReconnectNotice
                message="Gmail is not connected, so this message cannot be opened."
                reconnectUrl={props.reconnectUrl}
              />
            </div>
          </Match>

          <Match when={result().kind === 'not_found'}>
            <p role="alert" class="py-12 text-center">
              This email could not be found. It may have been deleted from Gmail
              since it was imported.
            </p>
          </Match>
        </Switch>
      </Loading>

      <EmailFrameSlot src={source.htmlUrl(props.id)} />
    </article>
  );
}
