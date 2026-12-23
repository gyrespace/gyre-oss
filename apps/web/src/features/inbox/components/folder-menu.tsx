import { createSignal, For, Show } from 'solid-js';
import {
  FOLDERS,
  type Folder,
  type FolderEntry,
  type LabelEntry,
  labelShape,
} from '../core/email';

type FolderMenuProps = {
  /** Every folder with its count, in menu order. */
  folders: readonly FolderEntry[];
  /** The address of a folder's page. */
  folderHref: (folder: Folder) => string;
  /** The person's labels, by name. */
  labels: readonly LabelEntry[];
  /** The address of a label's page. */
  labelHref: (id: string) => string;
};

const linkClass =
  'flex items-center justify-between gap-3 rounded-md px-3 py-1.5 text-sm text-slate-700 hover:bg-slate-200/60 aria-[current=page]:bg-sky-100 aria-[current=page]:font-medium aria-[current=page]:text-sky-900 dark:text-slate-300 dark:hover:bg-slate-800/60 dark:aria-[current=page]:bg-sky-950 dark:aria-[current=page]:text-sky-100';

/** Where this browser remembers whether the labels are folded away. */
const LABELS_FOLDED_KEY = 'gyre.labels-folded';

function readLabelsFolded(): boolean {
  try {
    return localStorage.getItem(LABELS_FOLDED_KEY) === 'true';
  } catch {
    return false;
  }
}

function saveLabelsFolded(folded: boolean) {
  try {
    localStorage.setItem(LABELS_FOLDED_KEY, String(folded));
  } catch {
    // Storage can be off; the choice then lasts until the page reloads.
  }
}

/**
 * The Gmail folders, as a column of links with the count Gmail shows
 * beside each: Inbox, Sent and the other folders, then the categories, then
 * the labels the person made, read only, which a button folds away. The
 * router marks the one being shown.
 */
export function FolderMenu(props: FolderMenuProps) {
  const [labelsFolded, setLabelsFolded] = createSignal(readLabelsFolded());
  const toggleLabels = () => {
    const folded = !labelsFolded();
    setLabelsFolded(folded);
    saveLabelsFolded(folded);
  };

  const count = (folder: Folder) =>
    props.folders.find((entry) => entry.folder === folder)?.count ?? null;

  const section = (name: 'folders' | 'categories') =>
    FOLDERS.filter((entry) => entry.section === name);

  const links = (name: 'folders' | 'categories') => (
    <For each={section(name)}>
      {(entry) => (
        <a href={props.folderHref(entry.folder)} class={linkClass}>
          <span class="truncate">{entry.name}</span>
          <Show when={count(entry.folder)}>
            {(shown) => (
              <span class="text-xs font-semibold tabular-nums">
                {shown().toLocaleString()}
                <span class="sr-only">
                  {entry.folder === 'drafts' ? ' drafts' : ' unread'}
                </span>
              </span>
            )}
          </Show>
        </a>
      )}
    </For>
  );

  return (
    <nav aria-label="Gmail folders" class="flex flex-col gap-0.5">
      {links('folders')}
      <h2 class="mt-4 px-3 pb-1 text-xs font-medium text-slate-500 dark:text-slate-400">
        Categories
      </h2>
      {links('categories')}

      <Show when={props.labels.length > 0}>
        <h2 class="mt-4 pb-1 text-xs font-medium text-slate-500 dark:text-slate-400">
          <button
            type="button"
            onClick={toggleLabels}
            aria-expanded={labelsFolded() ? 'false' : 'true'}
            aria-controls="folder-menu-labels"
            class="flex w-full items-center justify-between rounded-md px-3 py-0.5 hover:bg-slate-200/60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:hover:bg-slate-800/60"
          >
            Labels
            <svg
              viewBox="0 0 20 20"
              fill="currentColor"
              aria-hidden="true"
              class={[
                'size-4 transition-transform',
                { '-rotate-90': labelsFolded() },
              ]}
            >
              <path
                fill-rule="evenodd"
                d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z"
                clip-rule="evenodd"
              />
            </svg>
          </button>
        </h2>
        <div
          id="folder-menu-labels"
          hidden={labelsFolded()}
          class="flex flex-col gap-0.5"
        >
          <For each={props.labels}>
            {(label) => (
              <a
                href={props.labelHref(label.id)}
                title={label.name}
                class={linkClass}
                style={{
                  'padding-left': `${0.75 + labelShape(label.name).depth}rem`,
                }}
              >
                <span class="truncate">{labelShape(label.name).text}</span>
                <Show when={label.unread > 0}>
                  <span class="text-xs font-semibold tabular-nums">
                    {label.unread.toLocaleString()}
                    <span class="sr-only"> unread</span>
                  </span>
                </Show>
              </a>
            )}
          </For>
        </div>
      </Show>
    </nav>
  );
}
