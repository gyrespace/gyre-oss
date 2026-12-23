import { PencilIcon } from '@app/components/app/icons';
import { For, Loading, type ParentComponent, useContext } from 'solid-js';
import { FolderMenu } from '../components/folder-menu';
import { InboxContext } from '../context/inbox-context';
import { FOLDERS, type Folder } from '../core/email';
import { createFolders } from '../primitives/create-folders';

type MailShellProps = {
  /** The address of a folder's page. */
  folderHref: (folder: Folder) => string;
  /** The address of a label's page. */
  labelHref: (id: string) => string;
  /** The address of the compose page. */
  composeHref: string;
  /** How often to ask for the folder counts again. Tests shorten it. */
  pollIntervalMs?: number;
};

const chipClass =
  'shrink-0 rounded-full border border-slate-300 px-3 py-1 text-sm whitespace-nowrap aria-[current=page]:border-sky-700 aria-[current=page]:bg-sky-700 aria-[current=page]:text-white dark:border-slate-700';

/**
 * Gmail's pages: "New message" and the folder menu in a column of its own
 * beside whatever is shown, a folder's list or an opened email. On a narrow screen the menu
 * becomes a row of folders that scrolls sideways above the page.
 */
export const MailShell: ParentComponent<MailShellProps> = (props) => {
  const { folders, labels } = createFolders(
    useContext(InboxContext),
    props.pollIntervalMs
  );

  return (
    <div class="flex h-full min-h-0">
      {/* A shade between the page and the panel sets the folders apart.
          Each column scrolls on its own; `relative` keeps positioned
          content (screen-reader text among it) inside its column. */}
      <aside class="relative hidden w-56 shrink-0 overflow-y-auto border-r border-slate-200/80 bg-slate-50 px-2 py-4 md:block dark:border-slate-800 dark:bg-slate-900/60">
        <a
          href={props.composeHref}
          class="mb-3 flex items-center justify-center gap-2 rounded-md bg-sky-700 px-3 py-2 text-sm font-medium text-white hover:bg-sky-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700"
        >
          <PencilIcon />
          New message
        </a>
        <Loading
          fallback={
            <p class="px-3 text-sm text-slate-500 dark:text-slate-400">
              Loading folders…
            </p>
          }
        >
          <FolderMenu
            folders={folders()}
            folderHref={props.folderHref}
            labels={labels()}
            labelHref={props.labelHref}
          />
        </Loading>
      </aside>

      <div class="relative min-w-0 flex-1 overflow-y-auto">
        <nav
          aria-label="Gmail folders"
          class="flex gap-2 overflow-x-auto border-b border-slate-200 px-4 py-2 md:hidden dark:border-slate-800"
        >
          <For each={FOLDERS}>
            {(entry) => (
              <a href={props.folderHref(entry.folder)} class={chipClass}>
                {entry.name}
              </a>
            )}
          </For>
        </nav>

        {props.children}
      </div>
    </div>
  );
};
