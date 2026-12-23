import { For } from 'solid-js';
import type { ReleaseNotes } from '../core/release-notes';

type WhatsNewProps = {
  /** The release whose notes to list. */
  notes: ReleaseNotes;
  /** Whether this is the release running in this browser. */
  current?: boolean;
};

/**
 * What a release changed, folded into a dropdown under its version: a
 * native disclosure, so it opens with a click or the keyboard.
 */
export function WhatsNew(props: WhatsNewProps) {
  return (
    <details class="group py-1.5">
      <summary class="flex cursor-pointer list-none items-center gap-1.5 text-sm font-medium text-sky-700 hover:underline dark:text-sky-400 [&::-webkit-details-marker]:hidden">
        <span
          aria-hidden="true"
          class="inline-block transition-transform group-open:rotate-90"
        >
          ›
        </span>
        What’s new in {props.notes.version}
        {props.current && (
          <span class="ml-1 rounded-full bg-sky-50 px-2 py-0.5 text-xs font-normal text-sky-800 dark:bg-sky-950 dark:text-sky-300">
            This version
          </span>
        )}
      </summary>
      <ul class="mt-2 list-disc space-y-1 pl-6 text-sm text-slate-700 dark:text-slate-300">
        <For each={props.notes.points}>{(point) => <li>{point}</li>}</For>
      </ul>
    </details>
  );
}
