import { createContext } from 'solid-js';
import type { Note, NoteDraft } from '../core/note';

/**
 * What the notes feature needs from the outside world.
 *
 * `queries/api-notes-source.ts` implements it against the API; tests pass an
 * in-memory fake. Every method rejects with an `Error` whose message can be
 * shown to the user.
 */
export type NotesSource = {
  /** The most recent notes, newest first. */
  list(): Promise<Note[]>;
  /** Store a note and resolve with it. */
  create(draft: NoteDraft): Promise<Note>;
  /** Delete the note with `id`. */
  remove(id: string): Promise<void>;
};

export const NotesContext = createContext<NotesSource>();
