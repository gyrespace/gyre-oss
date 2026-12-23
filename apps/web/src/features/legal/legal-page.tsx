import { type ParentComponent, Show } from 'solid-js';

type LegalPageProps = {
  /** The page's title. */
  title: string;
  /** When the text last changed, as people read it. Policies give one. */
  updated?: string;
};

/**
 * The frame for a policy: a readable column with the title and the date it
 * last changed. Public: a policy can be read without an account.
 */
export const LegalPage: ParentComponent<LegalPageProps> = (props) => (
  <article class="mx-auto w-full max-w-2xl px-4 py-8 text-[15px] leading-relaxed text-slate-700 dark:text-slate-300 [&_a]:text-sky-700 [&_a]:underline [&_a]:underline-offset-2 dark:[&_a]:text-sky-400 [&_h2]:mt-8 [&_h2]:mb-2 [&_h2]:text-base [&_h2]:font-semibold [&_h2]:text-slate-900 dark:[&_h2]:text-slate-100 [&_li]:mt-1 [&_p]:mt-3 [&_ul]:mt-2 [&_ul]:list-disc [&_ul]:pl-5">
    <h1 class="text-2xl font-semibold text-slate-900 dark:text-slate-100">
      {props.title}
    </h1>
    <Show when={props.updated}>
      <p class="text-sm text-slate-500 dark:text-slate-400">
        Last updated {props.updated}
      </p>
    </Show>
    {props.children}
  </article>
);

/** Where questions about Gyre and these policies go. */
export const CONTACT_EMAIL = 'admin@gyrespace.com';
