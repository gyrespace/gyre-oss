import { SettingsIcon } from '@app/components/app/icons';
import { createSignal, flush, onSettled, Show } from 'solid-js';
import { Avatar } from './avatar';

type UserMenuProps = {
  /** The signed-in person's display name. */
  name: string;
  /** A name to show beside the avatar, if any: their first name. */
  shownName?: string;
  /** Classes for that name, for example to show it only sometimes. */
  shownNameClass?: string;
  /** The signed-in person's email address. */
  email: string;
  /** The letter shown in the avatar when there is no picture. */
  initial: string;
  /** The profile picture's address, or `null` when there is none. */
  avatarUrl: string | null;
  /** Where the settings page is. */
  settingsHref: string;
  /**
   * Which way the menu opens: `below` for a button at the top of the page,
   * `above` for one at the bottom of the sidebar.
   */
  placement: 'below' | 'above';
  /** True while the sign-out is in flight. */
  signingOut: boolean;
  /** Why the last sign-out failed, if it did. */
  problem: string | null;
  /** The person asked to sign out. */
  onSignOut: () => void;
};

/**
 * The signed-in person's avatar as a button. It opens a small menu that
 * says who is signed in, links to their settings, and holds the way out.
 *
 * The menu closes on Escape (returning focus to the button), on a click
 * anywhere outside it, and when focus moves out of it.
 */
export function UserMenu(props: UserMenuProps) {
  const [open, setOpen] = createSignal(false);
  let root: HTMLDivElement | undefined;
  let trigger: HTMLButtonElement | undefined;
  let firstItem: HTMLAnchorElement | undefined;

  const show = () => {
    setOpen(true);
    // Draw the menu now, so its first item can take focus.
    flush();
    firstItem?.focus();
  };

  const hide = (returnFocus: boolean) => {
    setOpen(false);

    if (returnFocus) {
      trigger?.focus();
    }
  };

  // A click outside closes the menu. Listening on the document is
  // component-level setup, so it lives in `onSettled` with its cleanup.
  onSettled(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (open() && root && !root.contains(event.target as Node)) {
        hide(false);
      }
    };

    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  });

  return (
    <div
      ref={(el) => {
        root = el;

        // Keys and focus that reach the wrapper come from the button and
        // the menu inside it; the wrapper itself is not interactive.
        el.addEventListener('keydown', (event) => {
          if (event.key === 'Escape' && open()) {
            event.preventDefault();
            hide(true);
          }
        });

        el.addEventListener('focusout', (event) => {
          // Tabbing past the last item leaves the menu: close it.
          const next = event.relatedTarget as Node | null;

          if (open() && next && !el.contains(next)) {
            hide(false);
          }
        });
      }}
      class="relative"
    >
      <button
        ref={(el) => {
          trigger = el;
        }}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open() ? 'true' : 'false'}
        aria-controls="user-menu"
        aria-label={`Account: ${props.name}`}
        title={props.email}
        onClick={() => (open() ? hide(false) : show())}
        class={[
          'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700',
          props.shownName
            ? 'flex max-w-full min-w-0 items-center gap-2.5 rounded-md p-1 pr-2 text-sm font-medium text-slate-800 hover:bg-slate-200/70 dark:text-slate-200 dark:hover:bg-slate-800/60'
            : 'rounded-full hover:opacity-90',
        ]}
      >
        <Avatar
          url={props.avatarUrl}
          initial={props.initial}
          class="size-8 shrink-0 text-sm"
        />
        <Show when={props.shownName}>
          {/* The button's label already names the person. */}
          <span aria-hidden="true" class={['truncate', props.shownNameClass]}>
            {props.shownName}
          </span>
        </Show>
      </button>

      <Show when={open()}>
        <div
          id="user-menu"
          role="menu"
          aria-label="Account"
          class={`absolute z-10 w-64 rounded-lg border ${
            props.placement === 'above'
              ? 'bottom-full left-0 mb-2'
              : 'top-full right-0 mt-2'
          } border-slate-200 bg-white py-1 text-sm shadow-lg dark:border-slate-800 dark:bg-slate-900`}
        >
          <div class="border-b border-slate-200 px-4 py-3 dark:border-slate-800">
            <p class="truncate font-medium">{props.name}</p>
            <p class="truncate text-slate-500 dark:text-slate-400">
              {props.email}
            </p>
          </div>

          <a
            ref={(el) => {
              firstItem = el;
            }}
            href={props.settingsHref}
            role="menuitem"
            onClick={() => hide(false)}
            class="flex items-center gap-2 px-4 py-2 hover:bg-slate-100 focus-visible:bg-slate-100 focus-visible:outline-none dark:hover:bg-slate-800 dark:focus-visible:bg-slate-800"
          >
            <SettingsIcon class="size-4 text-slate-500 dark:text-slate-400" />
            Settings
          </a>

          <Show when={props.problem}>
            <p role="alert" class="px-4 pt-3 text-red-700 dark:text-red-400">
              {props.problem}
            </p>
          </Show>

          <button
            type="button"
            role="menuitem"
            onClick={() => props.onSignOut()}
            disabled={props.signingOut}
            class="block w-full px-4 py-2 text-left hover:bg-slate-100 focus-visible:bg-slate-100 focus-visible:outline-none disabled:opacity-60 dark:hover:bg-slate-800 dark:focus-visible:bg-slate-800"
          >
            {props.signingOut ? 'Signing out…' : 'Sign out'}
          </button>
        </div>
      </Show>
    </div>
  );
}
