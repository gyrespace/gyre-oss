import { Loading, Show, useContext } from 'solid-js';
import { NoteForm } from '../components/note-form';
import { NoteList } from '../components/note-list';
import { NotesContext } from '../context/notes-context';
import { createNotes } from '../primitives/create-notes';

/** The notes page: write a note, see the recent ones, delete one. */
export function NotesView() {
  const notes = createNotes(useContext(NotesContext));

  return (
    <section class="mx-auto w-full max-w-2xl px-4 py-6">
      <h1 class="sr-only">Notes</h1>

      <NoteForm saving={notes.saving()} onSubmit={notes.addNote} />

      <Show when={notes.failure()}>
        {(message) => (
          <p
            role="alert"
            class="mt-4 rounded-md border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-300"
          >
            {message()}
          </p>
        )}
      </Show>

      <div class="mt-6">
        <Loading
          fallback={
            <p class="py-12 text-center text-slate-500 dark:text-slate-400">
              Loading notes…
            </p>
          }
        >
          <NoteList notes={notes.notes} onDelete={notes.removeNote} />
        </Loading>
      </div>
    </section>
  );
}
