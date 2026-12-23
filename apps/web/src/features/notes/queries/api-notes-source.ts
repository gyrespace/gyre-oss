import { toApiError } from '@app/lib/service-clients/api-service/api-error';
import {
  createNote,
  deleteNote,
  listNotes,
  type NoteResponse,
} from '@app/lib/service-clients/api-service/generated';
import type { NotesSource } from '../context/notes-context';
import type { Note } from '../core/note';

/** Translate the API's wire shape into the feature's vocabulary. */
export function decodeNote(wire: NoteResponse): Note {
  return {
    id: wire.id,
    title: wire.title,
    body: wire.body,
    createdAt: new Date(wire.created_at),
  };
}

/** The notes source the running app uses: the HTTP API. */
export const apiNotesSource: NotesSource = {
  async list() {
    const { data, error } = await listNotes();

    if (data === undefined) {
      throw toApiError(error);
    }

    return data.map(decodeNote);
  },

  async create(draft) {
    const { data, error } = await createNote({
      body: { title: draft.title, body: draft.body },
    });

    if (data === undefined) {
      throw toApiError(error);
    }

    return decodeNote(data);
  },

  async remove(id) {
    const { error, response } = await deleteNote({ path: { id } });

    // A successful delete has no body, so success is read from the status.
    if (!response?.ok) {
      throw toApiError(error);
    }
  },
};
