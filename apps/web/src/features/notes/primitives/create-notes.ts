import {
  action,
  createOptimistic,
  createOptimisticStore,
  createSignal,
  refresh,
} from 'solid-js';
import type { NotesSource } from '../context/notes-context';
import type { Note, NoteDraft } from '../core/note';

function failureMessage(error: unknown): string {
  return error instanceof Error ? error.message : 'Something went wrong.';
}

/**
 * The notes list and the actions that change it, with no markup.
 *
 * `notes` is not ready until the first load lands, so read it under a
 * `<Loading>` boundary; a failed load reaches the nearest `<Errored>`.
 * Failed actions do not throw: they set `failure` and resolve `false`.
 */
export function createNotes(source: NotesSource) {
  const [notes, setOptimisticNotes] = createOptimisticStore<Note[]>(
    () => source.list(),
    []
  );

  // True only while `addNote` runs: optimistic writes revert when it settles.
  const [saving, setSaving] = createOptimistic(false);

  // The message of the most recent failed action, until the next one starts.
  const [failure, setFailure] = createSignal<string | null>(null);

  const addNote = action(async function* (draft: NoteDraft) {
    setSaving(true);
    setFailure(null);

    try {
      await source.create(draft);
    } catch (error) {
      // `yield` re-enters the action's transaction after an await, so the
      // writes that follow land together when the action settles.
      yield;
      setFailure(failureMessage(error));
      return false;
    }

    yield;
    refresh(notes);
    return true;
  });

  const removeNote = action(async function* (id: string) {
    setFailure(null);

    // Show the note gone now. The guess reverts when the action settles:
    // onto the refreshed list on success, back to the old list on failure.
    setOptimisticNotes((list) => {
      const index = list.findIndex((note) => note.id === id);

      if (index !== -1) {
        list.splice(index, 1);
      }
    });

    let failed: string | null = null;

    try {
      await source.remove(id);
    } catch (error) {
      failed = failureMessage(error);
    }

    // Reload either way: when the delete failed because the note was already
    // gone, the fresh list is what stops it from reappearing.
    yield;
    setFailure(failed);
    refresh(notes);
    return failed === null;
  });

  return { notes, saving, failure, addNote, removeNote };
}
