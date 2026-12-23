import { paths } from '@app/routes/router';
import { Match, Switch } from 'solid-js';
import { appAddress, type HandBack } from '../core/hand-back';

type HandBackViewProps = {
  /** What to hand the app, or `null` when there is nothing. */
  handBack: HandBack | null;
};

/** Why a desktop sign-in failed, as people read it. */
const REASONS = {
  failed: 'Signing in didn’t finish. Go back to the Gyre app and try again.',
  unverified:
    'Google hasn’t verified this account’s email address, so Gyre can’t sign you in with it.',
} as const;

const button =
  'mt-6 inline-flex items-center rounded-lg bg-sky-600 px-5 py-2.5 text-sm font-medium text-white hover:bg-sky-700';

/**
 * The page a sign-in started by the desktop or iPhone app ends on, in the system
 * browser: it sends the result to the app, and offers a button in case the
 * browser asks first or the app did not open.
 */
export function HandBackView(props: HandBackViewProps) {
  return (
    <section class="mx-auto w-full max-w-md px-4 py-16 text-center text-slate-700 dark:text-slate-300">
      <Switch>
        <Match
          when={props.handBack?.kind === 'code' ? props.handBack : undefined}
        >
          {(handBack) => (
            <>
              <h1 class="text-2xl font-semibold text-slate-900 dark:text-slate-100">
                You’re signed in
              </h1>
              <p class="mt-3">
                Returning to the Gyre app. If it doesn’t open, use the button.
                You can close this tab afterwards.
              </p>
              <a class={button} href={appAddress(handBack())}>
                Open Gyre
              </a>
            </>
          )}
        </Match>
        <Match
          when={props.handBack?.kind === 'error' ? props.handBack : undefined}
        >
          {(handBack) => (
            <>
              <h1 class="text-2xl font-semibold text-slate-900 dark:text-slate-100">
                Couldn’t sign in
              </h1>
              <p class="mt-3">{REASONS[handBack().reason]}</p>
              <a class={button} href={appAddress(handBack())}>
                Back to the Gyre app
              </a>
            </>
          )}
        </Match>
        <Match when={props.handBack === null}>
          <h1 class="text-2xl font-semibold text-slate-900 dark:text-slate-100">
            Nothing to hand over
          </h1>
          <p class="mt-3">
            This page finishes signing in to the Gyre app, on a computer or an
            iPhone. Start from the app’s Continue with Google button.
          </p>
          <a class={button} href={paths()}>
            Go to Gyre
          </a>
        </Match>
      </Switch>
    </section>
  );
}
