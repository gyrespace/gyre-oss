import { CaretDownIcon } from '@app/components/app/icons';
import {
  createEffect,
  createSignal,
  For,
  type ParentComponent,
  Show,
} from 'solid-js';

/** Which of the listed rows to tick. */
export type Selection = 'all' | 'read' | 'unread' | 'starred' | 'unstarred';

const CHOICES: readonly { selection: Selection; name: string }[] = [
  { selection: 'all', name: 'All' },
  { selection: 'read', name: 'Read' },
  { selection: 'unread', name: 'Unread' },
  { selection: 'starred', name: 'Starred' },
  { selection: 'unstarred', name: 'Unstarred' },
];

type SelectMenuProps = {
  /** One was chosen: tick those rows and no others. */
  onChoose: (selection: Selection) => void;
};

/**
 * Gmail's select control: the "select all" checkbox, given as the child,
 * and an arrow beside it. The arrow opens a menu that ticks all rows,
 * or only those read, unread, starred or not. Arrow keys move through it;
 * Escape, or a click or focus anywhere else, closes it.
 */
export const SelectMenu: ParentComponent<SelectMenuProps> = (props) => {
  const [open, setOpen] = createSignal(false);
  let root: HTMLDivElement | undefined;
  let opener: HTMLButtonElement | undefined;

  const items = () => [
    ...(root?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []),
  ];

  createEffect(
    () => open(),
    (isOpen) => {
      if (!isOpen) {
        return;
      }

      items()[0]?.focus();

      const closeOutside = (event: Event) => {
        if (!root?.contains(event.target as Node)) {
          setOpen(false);
        }
      };
      document.addEventListener('pointerdown', closeOutside);
      document.addEventListener('focusin', closeOutside);

      return () => {
        document.removeEventListener('pointerdown', closeOutside);
        document.removeEventListener('focusin', closeOutside);
      };
    }
  );

  const close = () => {
    setOpen(false);
    opener?.focus();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = {
      ArrowDown: (at + 1) % all.length,
      ArrowUp: (at - 1 + all.length) % all.length,
      Home: 0,
      End: all.length - 1,
    }[event.key];

    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (next !== undefined) {
      event.preventDefault();
      all[next]?.focus();
    }
  };

  return (
    <div
      ref={(element) => (root = element)}
      class={[
        'relative flex items-center rounded-md',
        { 'bg-slate-200 dark:bg-slate-700': open() },
      ]}
    >
      {props.children}
      <button
        ref={(element) => (opener = element)}
        type="button"
        onClick={() => setOpen((isOpen) => !isOpen)}
        aria-haspopup="menu"
        aria-expanded={open() ? 'true' : 'false'}
        aria-label="Choose which to select"
        title="Choose which to select"
        class="-ml-2 flex h-8 w-7 cursor-pointer items-center justify-center rounded-md hover:bg-slate-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:hover:bg-slate-700"
      >
        <CaretDownIcon />
      </button>

      <Show when={open()}>
        <div
          role="menu"
          aria-label="Select"
          tabindex="-1"
          onKeyDown={onKeyDown}
          class="absolute top-full left-0 z-20 w-44 rounded-md border border-slate-200 bg-white py-1 shadow-lg dark:border-slate-700 dark:bg-slate-900"
        >
          <For each={CHOICES}>
            {(choice) => (
              <button
                type="button"
                role="menuitem"
                tabindex="-1"
                onClick={() => {
                  props.onChoose(choice.selection);
                  close();
                }}
                class="block w-full cursor-pointer py-2 pr-4 pl-11 text-left text-slate-900 hover:bg-slate-100 focus:bg-slate-100 focus:outline-none dark:text-slate-100 dark:hover:bg-slate-800 dark:focus:bg-slate-800"
              >
                {choice.name}
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
};
