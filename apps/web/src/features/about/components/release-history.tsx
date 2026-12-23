import { For } from 'solid-js';
import { newestFirst, type ReleaseNotes } from '../core/release-notes';
import { WhatsNew } from './whats-new';

type ReleaseHistoryProps = {
  /** Every release's notes, in any order. */
  releases: readonly ReleaseNotes[];
  /** The version running in this browser, marked in the list. */
  current: string;
};

/** Every release, newest first, each one's changes folded under it. */
export function ReleaseHistory(props: ReleaseHistoryProps) {
  return (
    <div class="mt-3 border-t border-slate-100 pt-3 dark:border-slate-800">
      <h3 class="text-sm font-medium">Release history</h3>
      <ul class="mt-1" aria-label="Release history">
        <For each={newestFirst(props.releases)}>
          {(notes) => (
            <li>
              <WhatsNew
                notes={notes}
                current={notes.version === props.current}
              />
            </li>
          )}
        </For>
      </ul>
    </div>
  );
}
