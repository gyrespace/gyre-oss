import { Errored, Loading, Show, useContext } from 'solid-js';
import { MailAccessContext } from '../context/mail-access-context';
import {
  connectionLine,
  GOOGLE_CONNECTIONS_URL,
  importLine,
  PERMISSION,
} from '../core/mail-access';

type MailAccessViewProps = {
  /** Where signing in again (to connect Gmail) starts. */
  signInUrl: string;
};

const row = 'grid gap-1 py-3 sm:grid-cols-[8rem_minmax(0,1fr)] sm:gap-4';
const term = 'text-sm text-slate-500 dark:text-slate-400';

/**
 * Settings' Gmail access section: whether Gyre can reach the person's Gmail
 * and until when, what it is allowed to do, how much mail is imported, and
 * where to change the permission (in their Google account).
 */
export function MailAccessView(props: MailAccessViewProps) {
  const state = useContext(MailAccessContext);

  return (
    <section
      aria-labelledby="mail-access-heading"
      class="rounded-2xl border border-slate-200 bg-white px-5 py-4 shadow-sm dark:border-slate-800 dark:bg-slate-900"
    >
      <h2 id="mail-access-heading" class="text-sm font-medium">
        Gmail access
      </h2>
      <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
        What Gyre may do with your Gmail, and for how long.
      </p>

      <Errored
        fallback={
          <p role="alert" class="mt-3 text-sm text-red-700 dark:text-red-400">
            Could not check your Gmail access. Try again later.
          </p>
        }
      >
        <Loading
          fallback={<p class="mt-3 text-sm text-slate-500">Checking…</p>}
        >
          <dl class="mt-2 divide-y divide-slate-100 dark:divide-slate-800">
            <div class={row}>
              <dt class={term}>Status</dt>
              <dd class="flex items-center gap-2 text-sm">
                <span
                  aria-hidden="true"
                  class={[
                    'size-2 shrink-0 rounded-full',
                    state.access().connected
                      ? 'bg-emerald-500'
                      : 'bg-slate-400',
                  ]}
                />
                {connectionLine(state.access())}
              </dd>
            </div>
            <div class={row}>
              <dt class={term}>Permission</dt>
              <dd class="text-sm">{PERMISSION}</dd>
            </div>
            <div class={row}>
              <dt class={term}>Your mail</dt>
              <dd class="text-sm">{importLine(state.access())}</dd>
            </div>
          </dl>

          <Show when={!state.access().connected}>
            <a
              href={props.signInUrl}
              target="_self"
              class="mt-2 inline-flex rounded-full bg-sky-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-sky-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700"
            >
              Connect Gmail
            </a>
          </Show>
        </Loading>
      </Errored>

      <p class="mt-4 border-t border-slate-100 pt-3 text-xs text-slate-500 dark:border-slate-800 dark:text-slate-400">
        Access ends about an hour after each sign-in; Gyre keeps it only in
        memory and never asks for ongoing access. To take it away, or to choose
        again what Gyre may do, remove Gyre in your{' '}
        <a
          href={GOOGLE_CONNECTIONS_URL}
          target="_blank"
          rel="noopener noreferrer"
          class="text-sky-700 underline underline-offset-2 dark:text-sky-400"
        >
          Google account’s third-party connections
        </a>
        , then sign in again. Mail already imported stays in Gyre until you
        delete your account.
      </p>
    </section>
  );
}
