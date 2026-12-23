import { RequireUser } from '@app/features/auth/views/require-user';
import { NotesContext } from './context/notes-context';
import { apiNotesSource } from './queries/api-notes-source';
import { NotesView } from './views/notes-view';

/**
 * The notes feature as the app mounts it: the view wired to the real API,
 * shown only to a signed-in user.
 * This is the only module in the feature that knows about production
 * dependencies; everything under it takes them from `NotesContext`.
 */
export default function Notes() {
  return (
    <RequireUser>
      <NotesContext value={apiNotesSource}>
        <NotesView />
      </NotesContext>
    </RequireUser>
  );
}
