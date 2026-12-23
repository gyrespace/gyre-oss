import { SessionContext } from '@app/features/auth/context/session-context';
import { RequireUser } from '@app/features/auth/views/require-user';
import { paths } from '@app/routes/router';
import {
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from '@solidjs/router';
import { onSettled, useContext } from 'solid-js';
import { InboxContext } from './context/inbox-context';
import { folderName, isFolder, isLabelId, type MailView } from './core/email';
import { isUuid, uuidFromEmailCode } from './core/email-code';
import { emailHref, folderHref, labelHref } from './inbox';
import { apiInboxSource } from './queries/api-inbox-source';
import { EmailView } from './views/email-view';
import { MailShell } from './views/mail-shell';

/**
 * The page for one opened email, as the app mounts it at
 * `/mail/:folder/:email` and `/label/:label/:email`: the folder or label it
 * was opened from, which the way back returns to, and the email's short
 * code (core/email-code), turned back into its id here.
 *
 * The former address, `/emails/<id>?folder=…` (or `?label=…`), is moved to
 * the new one, so links and bookmarks from before still open the email.
 */
export default function Email() {
  const session = useContext(SessionContext);
  const params = useParams();
  const [search] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  const former = () => location.pathname.startsWith('/emails/');

  // Where it was opened from: the path's label or folder, or, on the former
  // address, `?label=` or `?folder=`; the inbox by default.
  const view = (): MailView => {
    const label = former() ? search.label : params.label;
    if (typeof label === 'string' && isLabelId(label)) {
      return { kind: 'label', id: label };
    }
    const folder = former() ? search.folder : params.folder;
    return {
      kind: 'folder',
      folder: typeof folder === 'string' && isFolder(folder) ? folder : 'inbox',
    };
  };

  // The email's id: from its code, or as written on the former address.
  // The routes match only valid codes, so the empty fallback is never
  // asked for.
  const id = () =>
    (former() ? params.id : uuidFromEmailCode(params.email)) ?? '';

  const back = () => {
    const from = view();
    return from.kind === 'label'
      ? { href: labelHref(from.id), name: 'the label' }
      : { href: folderHref(from.folder), name: folderName(from.folder) };
  };

  onSettled(() => {
    const current = id();
    if (former() && isUuid(current)) {
      navigate(emailHref(current.toLowerCase(), view()), { replace: true });
    }
  });

  return (
    <RequireUser>
      <InboxContext value={apiInboxSource}>
        <MailShell
          folderHref={folderHref}
          labelHref={labelHref}
          composeHref={String(paths.compose)}
        >
          <EmailView
            id={id()}
            reconnectUrl={session.signInUrl}
            inboxHref={back().href}
            inboxName={back().name}
            selfAddress={session.user()?.email ?? null}
          />
        </MailShell>
      </InboxContext>
    </RequireUser>
  );
}
