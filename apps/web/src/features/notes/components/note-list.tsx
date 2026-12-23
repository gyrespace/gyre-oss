import { For, Show } from 'solid-js';
import type { Note } from '../core/note';

type NoteListProps = {
  /** Notes to show, in display order. */
  notes: readonly Note[];
  /** The user asked to delete the note with this id. */
  onDelete: (id: string) => void;
};

const createdAtFormat = new Intl.DateTimeFormat(undefined, {
  dateStyle: 'medium',
  timeStyle: 'short',
});

/** The list of notes. It renders what it is given and reports delete clicks. */
export function NoteList(props: NoteListProps) {
  return (
    <Show
      when={props.notes.length > 0}
      fallback={
        <p class="py-12 text-center text-slate-500 dark:text-slate-400">
          No notes yet. Write the first one above.
        </p>
      }
    >
      <ul class="space-y-3">
        <For each={props.notes}>
          {(note) => (
            <li class="rounded-xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900">
              <div class="flex items-start justify-between gap-4">
                <h2 class="font-medium break-words">{note.title}</h2>

                <button
                  type="button"
                  onClick={() => props.onDelete(note.id)}
                  aria-label={`Delete note: ${note.title}`}
                  class="shrink-0 rounded-md px-2 py-1 text-sm text-slate-500 hover:bg-red-50 hover:text-red-700 focus-visible:outline-2 focus-visible:outline-red-700 dark:text-slate-400 dark:hover:bg-red-950 dark:hover:text-red-400"
                >
                  Delete
                </button>
              </div>

              <Show when={note.body !== ''}>
                <p class="mt-1 break-words whitespace-pre-wrap text-slate-700 dark:text-slate-300">
                  {note.body}
                </p>
              </Show>

              <time
                datetime={note.createdAt.toISOString()}
                class="mt-2 block text-xs text-slate-500 dark:text-slate-400"
              >
                {createdAtFormat.format(note.createdAt)}
              </time>
            </li>
          )}
        </For>
      </ul>
    </Show>
  );
}
