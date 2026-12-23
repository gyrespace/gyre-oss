import { paths } from '@app/routes/router';
import { For, Show } from 'solid-js';
import type { DeletedAccount } from '../context/session-context';
import { GoogleButton } from './google-button';

type SignInCardProps = {
  /** Where the sign-in button sends the browser. */
  signInUrl: string;
  /** Why the last attempt failed, if one did. */
  problem: string | null;
  /** The account was just deleted in this page, and how that went. */
  deleted?: DeletedAccount | null;
};

/** Where a person removes apps from their Google account. */
const GOOGLE_CONNECTIONS_URL = 'https://myaccount.google.com/connections';

/** What Gyre does, one card each. Only what the app does today. */
const FEATURES: readonly { title: string; text: string }[] = [
  {
    title: 'Your whole mailbox',
    text: 'Inbox, Starred, Important, Sent, Drafts, Spam and Trash, Gmail’s categories and your own labels, imported from Gmail and kept up to date while you use Gyre.',
  },
  {
    title: 'Conversations',
    text: 'Messages grouped the way Gmail groups them. Open one to read every message in it, oldest first.',
  },
  {
    title: 'Reply and forward',
    text: 'Answer from the conversation, with the original quoted beneath, or forward it with its images.',
  },
  {
    title: 'Write new mail',
    text: 'Compose and send from your own Gmail address. What you send appears in Sent, in Gyre and in Gmail.',
  },
  {
    title: 'Notes',
    text: 'Keep notes beside your mail, private to your account.',
  },
  {
    title: 'Made yours',
    text: 'Light or dark, a sidebar that folds away, and your own display name and picture.',
  },
];

/** How Gyre treats the mail it shows. Each says what the code does. */
const PROTECTIONS: readonly { title: string; text: string }[] = [
  {
    title: 'Encrypted when stored',
    text: 'The sender, recipients, subject, preview and label names Gyre keeps are encrypted (AES-256) before they reach its database.',
  },
  {
    title: 'Message text is never stored',
    text: 'A message’s text and images are fetched from Gmail when you open it, and not kept.',
  },
  {
    title: 'Safe to open',
    text: 'Emails are shown in a sandbox that stops their content from running code, and images load through Gyre, so senders do not learn your address.',
  },
  {
    title: 'No ads, no selling, no AI training',
    text: 'Your mail is used only to show it to you. It is never sold, never used for advertising and never used to train AI models.',
  },
  {
    title: 'Short-lived access',
    text: 'Google’s permission lasts about an hour after you sign in and is kept only in memory. Gyre does not ask for ongoing access.',
  },
  {
    title: 'Leave whenever you like',
    text: 'Delete your account in Settings and everything Gyre stored for you is deleted at once. Your Gmail itself is not changed.',
  },
];

const STEPS: readonly { title: string; text: string }[] = [
  {
    title: 'Sign in with Google',
    text: 'Use the Google account whose Gmail you want to see.',
  },
  {
    title: 'Allow Gmail access',
    text: 'Google asks whether Gyre may read, compose and send mail. Without it you can still use notes.',
  },
  {
    title: 'Your mail arrives',
    text: 'The newest mail shows first; the rest of your mailbox follows in the background.',
  },
];

/**
 * What a signed-out visitor sees: what Gyre is, what it does, how it
 * treats their mail, and one way in. Google's review reads this page as
 * the app's home page, so every claim here must stay true of the code.
 */
export function SignInCard(props: SignInCardProps) {
  return (
    <div class="space-y-20 pt-6 pb-10">
      <Show when={props.deleted}>
        {(deleted) => (
          <div
            role="status"
            class="mx-auto max-w-2xl rounded-xl border border-emerald-200 bg-emerald-50 px-5 py-4 text-sm text-emerald-900 dark:border-emerald-900 dark:bg-emerald-950/60 dark:text-emerald-200"
          >
            <p class="font-medium">Your account has been deleted.</p>
            <Show
              when={deleted().googleAccessRevoked}
              fallback={
                <p class="mt-1">
                  Everything Gyre stored for you is gone, but Gyre could not
                  withdraw its access in your Google account (that is possible
                  only for about an hour after signing in). Remove Gyre in your{' '}
                  <a
                    href={GOOGLE_CONNECTIONS_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    class="font-medium underline underline-offset-2"
                  >
                    Google account’s third-party connections
                  </a>
                  .
                </p>
              }
            >
              <p class="mt-1">
                Everything Gyre stored for you is gone, and its access to your
                Google account has been withdrawn. Signing in again will ask for
                permission afresh.
              </p>
            </Show>
          </div>
        )}
      </Show>

      <section aria-labelledby="welcome-title" class="text-center">
        <h1
          id="welcome-title"
          class="text-3xl font-semibold tracking-tight text-balance sm:text-4xl"
        >
          Your Gmail and your notes, in one calm place
        </h1>
        <p class="mx-auto mt-4 max-w-2xl text-lg text-pretty text-slate-600 dark:text-slate-400">
          Gyre is a fast, private web app for reading, answering and writing
          your Gmail, with notes beside it. Sign in with your Google account to
          begin.
        </p>

        <Show when={props.problem}>
          <p
            role="alert"
            class="mx-auto mt-6 max-w-md rounded-md border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-300"
          >
            {props.problem}
          </p>
        </Show>

        <div class="mt-8">
          <GoogleButton signInUrl={props.signInUrl} />
        </div>
        <p class="mx-auto mt-4 max-w-md text-xs text-pretty text-slate-500 dark:text-slate-400">
          Google will ask you to let Gyre read, compose and send mail from your
          Gmail. Gyre shows your messages and sends only what you write here. It
          cannot permanently delete anything.
        </p>
      </section>

      <section aria-labelledby="features-title">
        <h2 id="features-title" class="text-center text-2xl font-semibold">
          What you can do
        </h2>
        <ul class="mt-8 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          <For each={FEATURES}>
            {(feature) => (
              <li class="rounded-xl border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-800 dark:bg-slate-900">
                <h3 class="font-semibold">{feature.title}</h3>
                <p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
                  {feature.text}
                </p>
              </li>
            )}
          </For>
        </ul>
      </section>

      <section
        aria-labelledby="privacy-title"
        class="rounded-2xl bg-slate-100 px-6 py-10 sm:px-10 dark:bg-slate-900/60"
      >
        <h2 id="privacy-title" class="text-center text-2xl font-semibold">
          Private by design
        </h2>
        <ul class="mt-8 grid gap-x-8 gap-y-6 sm:grid-cols-2">
          <For each={PROTECTIONS}>
            {(protection) => (
              <li>
                <h3 class="font-semibold">{protection.title}</h3>
                <p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
                  {protection.text}
                </p>
              </li>
            )}
          </For>
        </ul>
        <p class="mt-8 text-center text-sm">
          <a
            href={String(paths.privacy)}
            class="font-medium text-sky-700 underline underline-offset-2 hover:text-sky-800 dark:text-sky-400"
          >
            Read the Privacy Policy
          </a>
        </p>
      </section>

      <section aria-labelledby="steps-title">
        <h2 id="steps-title" class="text-center text-2xl font-semibold">
          How it works
        </h2>
        <ol class="mt-8 grid gap-6 sm:grid-cols-3">
          <For each={STEPS}>
            {(step, index) => (
              <li class="text-center">
                <span
                  aria-hidden="true"
                  class="mx-auto flex size-9 items-center justify-center rounded-full bg-sky-700 text-sm font-semibold text-white"
                >
                  {index() + 1}
                </span>
                <h3 class="mt-3 font-semibold">{step.title}</h3>
                <p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
                  {step.text}
                </p>
              </li>
            )}
          </For>
        </ol>
      </section>

      <section aria-labelledby="start-title" class="text-center">
        <h2 id="start-title" class="text-2xl font-semibold">
          Ready to begin?
        </h2>
        <div class="mt-6">
          <GoogleButton signInUrl={props.signInUrl} />
        </div>
      </section>
    </div>
  );
}
