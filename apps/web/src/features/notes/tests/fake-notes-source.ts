import type { NotesSource } from '../context/notes-context';
import type { Note } from '../core/note';

/**
 * An in-memory `NotesSource` for tests. `failNext` makes the next create or
 * remove reject with that message, once.
 */
export function createFakeNotesSource(initial: Note[] = []) {
  let notes = [...initial];
  let nextId = 1;
  let failure: string | null = null;

  const takeFailure = () => {
    const message = failure;
    failure = null;

    if (message !== null) {
      throw new Error(message);
    }
  };

  const source: NotesSource = {
    async list() {
      return [...notes];
    },

    async create(draft) {
      takeFailure();

      const note: Note = {
        id: `created-${nextId++}`,
        title: draft.title.trim(),
        body: draft.body,
        createdAt: new Date(0),
      };
      notes = [note, ...notes];
      return note;
    },

    async remove(id) {
      takeFailure();
      notes = notes.filter((note) => note.id !== id);
    },
  };

  return {
    source,
    failNext(message: string) {
      failure = message;
    },
  };
}
