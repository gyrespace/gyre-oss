import { SessionContext } from '@app/features/auth/context/session-context';
import { RequireUser } from '@app/features/auth/views/require-user';
import { paths } from '@app/routes/router';
import { useParams } from '@solidjs/router';
import { useContext } from 'solid-js';
import { InboxContext } from './context/inbox-context';
import { type Folder, isFolder, isLabelId, type MailView } from './core/email';
import { emailCode, isUuid } from './core/email-code';
import { apiInboxSource } from './queries/api-inbox-source';
import { InboxView } from './views/inbox-view';
import { MailShell } from './views/mail-shell';

/** The address of a folder's page; the inbox's is the home page. */
export function folderHref(folder: Folder): string {
  return folder === 'inbox' ? String(paths()) : String(paths.mail(folder));
}

/** The address of a label's page. */
export function labelHref(id: string): string {
  return String(paths.label(id));
}

/**
 * The address of an email opened from `view`, which its page returns to:
 * `/mail/<folder>/<code>` or `/label/<label>/<code>`, the email named by its
 * short code. An id that isn't a UUID has no code and keeps the former
 * `/emails/<id>?folder=…` form.
 */
export function emailHref(id: string, view: MailView): string {
  if (isUuid(id)) {
    const code = emailCode(id);
    return view.kind === 'folder'
      ? `${String(paths.mail(view.folder))}/${code}`
      : `${labelHref(view.id)}/${code}`;
  }
  const from =
    view.kind === 'folder' ? `folder=${view.folder}` : `label=${view.id}`;
  return `${String(paths.emails(id))}?${from}`;
}

/**
 * A folder's or label's page as the app mounts it, at `/` for the inbox,
 * `/mail/:folder` for the other folders and `/label/:label` for labels: the folder menu beside the folder's mail,
 * wired to the real API, shown only to a signed-in user. This module and
 * its siblings `email.tsx` and `compose.tsx` are the only ones in the
 * feature that know about production dependencies; everything under them
 * takes them from `InboxContext` and props.
 */
export default function Inbox() {
  const session = useContext(SessionContext);
  const params = useParams();
  // The routes only match folder names and label ids; the home page has
  // neither.
  const view = (): MailView => {
    if (isLabelId(params.label)) {
      return { kind: 'label', id: params.label };
    }
    return {
      kind: 'folder',
      folder: isFolder(params.folder) ? params.folder : 'inbox',
    };
  };

  return (
    <RequireUser>
      <InboxContext value={apiInboxSource}>
        <MailShell
          folderHref={folderHref}
          labelHref={labelHref}
          composeHref={String(paths.compose)}
        >
          <InboxView
            view={view()}
            reconnectUrl={session.signInUrl}
            composeHref={String(paths.compose)}
            emailHref={(id) => emailHref(id, view())}
            // The import's progress is for development; in production
            // mail simply appears as it is copied.
            showImportProgress={import.meta.env.DEV}
          />
        </MailShell>
      </InboxContext>
    </RequireUser>
  );
}
