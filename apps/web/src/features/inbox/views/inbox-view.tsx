import { LoadingIndicator } from '@app/components/app/loading';
import {
  createMemo,
  isPending,
  Loading,
  Match,
  Show,
  Switch,
  useContext,
} from 'solid-js';
import { EmailList } from '../components/email-list';
import { ImportBanner } from '../components/import-banner';
import { ReconnectNotice } from '../components/reconnect-notice';
import { InboxContext } from '../context/inbox-context';
import { folderName, listsRecipients, type MailView } from '../core/email';
import { createInbox } from '../primitives/create-inbox';
import { createMarking, type RowChange } from '../primitives/create-marking';
import { createSelection } from '../primitives/create-selection';

type InboxViewProps = {
  /** The folder or label to list. */
  view: MailView;
  /** Where to send the browser to import again: the sign-in address. */
  reconnectUrl: string;
  /** The address of the compose page. */
  composeHref: string;
  /** The address of the page that opens the email with this id. */
  emailHref: (id: string) => string;
  /** How often to ask again while new mail can arrive. Tests shorten it. */
  pollIntervalMs?: number;
  /**
   * Whether to show how the import is coming along: the line while it
   * runs, and its counts. No when not said.
   */
  showImportProgress?: boolean;
};

/**
 * One Gmail folder's or label's mail, newest first. The home page is the
 * inbox.
 */
export function InboxView(props: InboxViewProps) {
  const source = useContext(InboxContext);
  const { inbox, canShowOlder, showOlder, reload } = createInbox(
    source,
    () => props.view,
    props.pollIntervalMs
  );

  const { selected, select, selectOnly } = createSelection(() => props.view);

  const { marking, problem, mark, starring, star } = createMarking(
    source,
    () => props.view,
    reload
  );

  // A star changes the moment it is clicked.
  const conversations = createMemo(() =>
    inbox().conversations.map((conversation) => {
      const starred = starring().get(conversation.latest.id);
      return starred === undefined
        ? conversation
        : { ...conversation, starred };
    })
  );

  const markRows = async (ids: string[], change: RowChange) => {
    // A failed try keeps the rows ticked, to try again.
    if (await mark(ids, change)) {
      selectOnly([]);
      reload();
    }
  };

  /** The list's name: the folder's, or the label's as Gmail has it. */
  const title = createMemo(async () => {
    const view = props.view;

    if (view.kind === 'folder') {
      return folderName(view.folder);
    }

    const labels = await source.labels();
    return labels.find((label) => label.id === view.id)?.name ?? 'Label';
  });

  const isInbox = () =>
    props.view.kind === 'folder' && props.view.folder === 'inbox';

  return (
    <section class="px-2 py-3 sm:px-4">
      {/* The folder column already marks where you are, so the name is for
          screen readers only. */}
      <h1 class="sr-only">
        <Loading fallback="…">{title()}</Loading>
      </h1>

      <div class="flex items-center justify-end gap-4 px-4 py-2 md:hidden">
        {/* The folder column has "New message"; this one is for a narrow
            screen, where the column is folded away. */}
        <a
          href={props.composeHref}
          class="rounded-md px-3 py-1.5 text-sm font-medium text-sky-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 md:hidden dark:text-sky-400 dark:hover:bg-slate-800"
        >
          Compose
        </a>
      </div>

      <Loading
        fallback={
          <p class="py-12 text-center text-slate-500 dark:text-slate-400">
            {isInbox() ? 'Loading your inbox…' : 'Loading…'}
          </p>
        }
      >
        <div class="mt-1 px-4">
          <ImportBanner
            import={inbox().import}
            reconnectUrl={props.reconnectUrl}
            showProgress={props.showImportProgress ?? false}
          />
        </div>

        {/* Imported mail outlives the connection. When there is mail but no
            connection, say what still works and what does not. */}
        <Show
          when={!inbox().mailboxConnected && inbox().conversations.length > 0}
        >
          <div class="mt-3 px-4">
            <ReconnectNotice
              message="Gmail is no longer connected, so messages cannot be opened or sent."
              reconnectUrl={props.reconnectUrl}
            />
          </div>
        </Show>

        <div class="mt-1">
          <Show
            when={inbox().conversations.length > 0}
            fallback={
              <Switch>
                <Match when={inbox().import.status === 'completed'}>
                  <p class="py-12 text-center text-slate-500 dark:text-slate-400">
                    {isInbox()
                      ? 'Your inbox is empty.'
                      : `No emails in ${title()}.`}
                  </p>
                </Match>
                {/* A new account's mail is still on its way from Gmail: say
                    so, rather than showing an empty page. */}
                <Match when={inbox().import.status === 'running'}>
                  <LoadingIndicator
                    label={isInbox() ? 'Loading your inbox…' : 'Loading…'}
                  />
                </Match>
              </Switch>
            }
          >
            <Show when={problem()}>
              {(message) => (
                <p
                  role="alert"
                  class="px-4 py-2 text-sm text-red-700 dark:text-red-400"
                >
                  {message()}
                </p>
              )}
            </Show>
            <EmailList
              conversations={conversations()}
              now={new Date()}
              emailHref={props.emailHref}
              selected={selected()}
              onSelect={select}
              onSelectOnly={selectOnly}
              onMark={markRows}
              marking={marking()}
              inTrash={
                props.view.kind === 'folder' && props.view.folder === 'trash'
              }
              onStar={star}
              showRecipients={
                props.view.kind === 'folder' &&
                listsRecipients(props.view.folder)
              }
            />

            <Show when={canShowOlder()}>
              <div class="mt-4 flex justify-center">
                <button
                  type="button"
                  onClick={showOlder}
                  disabled={isPending(() => inbox())}
                  class="rounded-md border border-slate-300 px-4 py-2 text-sm font-medium hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800"
                >
                  {isPending(() => inbox())
                    ? 'Loading older emails…'
                    : 'Show older emails'}
                </button>
              </div>
            </Show>
          </Show>
        </div>
      </Loading>
    </section>
  );
}
