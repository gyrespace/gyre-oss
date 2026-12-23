import { SessionContext } from '@app/features/auth/context/session-context';
import { RequireUser } from '@app/features/auth/views/require-user';
import { paths } from '@app/routes/router';
import { useContext } from 'solid-js';
import { InboxContext } from './context/inbox-context';
import { apiInboxSource } from './queries/api-inbox-source';
import { ComposeView } from './views/compose-view';

/** The page for writing a new message, as the app mounts it at `/compose`. */
export default function Compose() {
  const session = useContext(SessionContext);

  return (
    <RequireUser>
      <InboxContext value={apiInboxSource}>
        <ComposeView
          reconnectUrl={session.signInUrl}
          inboxHref={String(paths())}
        />
      </InboxContext>
    </RequireUser>
  );
}
