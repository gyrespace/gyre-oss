import { paths } from '@app/routes/router';
import type { JSX } from '@solidjs/web';
import { createSignal, Show } from 'solid-js';
import { Brand } from './brand';
import { MailIcon, NotesIcon, SidebarIcon } from './icons';

type SidebarProps = {
  /** Whether a Gmail page is shown, which the Gmail link stands for. */
  inGmail: boolean;
  /**
   * The account menu, at the bottom. Given the classes for any name it
   * shows, which keep the name hidden while the sidebar is folded.
   */
  account: (nameClass: string | undefined) => JSX.Element;
};

/** Where this browser remembers whether the sidebar is folded. */
const FOLDED_KEY = 'gyre.sidebar-folded';
/** Where this browser remembers how wide the sidebar was dragged. */
const WIDTH_KEY = 'gyre.sidebar-width';

/** How wide the sidebar can be dragged, in pixels, and where it starts. */
export const SIDEBAR_WIDTH = { min: 180, max: 400, initial: 240 } as const;
/** How far one arrow key press moves the edge. */
const KEY_STEP = 16;

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function save(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage can be off; the choice then lasts until the page reloads.
  }
}

/** `width` kept within the range the sidebar can be dragged to. */
export function clampWidth(width: number): number {
  if (!Number.isFinite(width)) {
    return SIDEBAR_WIDTH.initial;
  }
  return Math.round(
    Math.min(SIDEBAR_WIDTH.max, Math.max(SIDEBAR_WIDTH.min, width))
  );
}

function readWidth(): number {
  const stored = read(WIDTH_KEY);
  return stored === null ? SIDEBAR_WIDTH.initial : clampWidth(Number(stored));
}

// The router marks the current page's link with `aria-current`.
const linkClass =
  'flex items-center gap-3 rounded-md px-3 py-2 text-sm text-slate-700 hover:bg-slate-200/70 aria-[current=page]:bg-slate-200 aria-[current=page]:font-medium aria-[current=page]:text-slate-900 dark:text-slate-300 dark:hover:bg-slate-800/60 dark:aria-[current=page]:bg-slate-800 dark:aria-[current=page]:text-slate-100';

/**
 * Folded, a name is kept only for screen readers, until the pointer is over
 * the sidebar or the keyboard is in it: then the whole menu shows.
 */
const PEEK_NAME =
  'sr-only group-hover/sidebar:not-sr-only group-has-[:focus-visible]/sidebar:not-sr-only';

/**
 * The app's sections (Gmail, Notes) and the account menu, in a column at the
 * left. A button folds it to a strip of icons and back; this browser
 * remembers which. Folded, the whole menu slides out over the page while
 * the pointer is over the strip or the keyboard is in it, and the page
 * underneath stays where it is. Open, its right edge drags to resize it
 * (arrow keys too, once the edge has focus; a double click resets it), and
 * this browser remembers the width.
 */
export function Sidebar(props: SidebarProps) {
  const [folded, setFolded] = createSignal(read(FOLDED_KEY) === 'true');
  const toggle = () => {
    const next = !folded();
    setFolded(next);
    save(FOLDED_KEY, String(next));
  };

  const [width, setWidth] = createSignal(readWidth());
  // A write is read back only after the update settles, so the new width
  // is kept here, not read from the signal.
  const resizeTo = (next: number) => {
    const clamped = clampWidth(next);
    setWidth(clamped);
    save(WIDTH_KEY, String(clamped));
  };

  // Dragging: the edge follows the pointer from where it was pressed.
  let dragFrom: { x: number; width: number } | undefined;
  let dragged = width();
  const startDrag = (event: PointerEvent) => {
    if (event.button !== 0) {
      return;
    }
    event.preventDefault();
    // Keep getting the moves when the pointer runs ahead of the edge.
    (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
    dragFrom = { x: event.clientX, width: width() };
    dragged = width();
    // No text is selected while the edge moves.
    document.body.style.userSelect = 'none';
  };
  const drag = (event: PointerEvent) => {
    if (dragFrom) {
      dragged = clampWidth(dragFrom.width + event.clientX - dragFrom.x);
      setWidth(dragged);
    }
  };
  const endDrag = () => {
    if (dragFrom) {
      dragFrom = undefined;
      document.body.style.userSelect = '';
      save(WIDTH_KEY, String(dragged));
    }
  };
  const resizeByKey = (event: KeyboardEvent) => {
    const moves: Record<string, number> = {
      ArrowLeft: width() - KEY_STEP,
      ArrowRight: width() + KEY_STEP,
      Home: SIDEBAR_WIDTH.min,
      End: SIDEBAR_WIDTH.max,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      resizeTo(next);
    }
  };

  const label = (text: string) => (
    <span class={folded() ? PEEK_NAME : undefined}>{text}</span>
  );

  return (
    // Folded, the column keeps the strip's width and the menu inside it is
    // laid over the page, so widening it moves nothing else.
    <aside
      class={[
        'group/sidebar relative hidden shrink-0 md:flex',
        { 'w-16': folded() },
      ]}
      style={{
        width: folded() ? undefined : `${width()}px`,
        '--sidebar-width': `${width()}px`,
      }}
    >
      <div
        class={[
          'flex h-full flex-col py-4',
          folded()
            ? 'absolute inset-y-0 left-0 z-30 w-16 overflow-hidden bg-slate-100 px-2 transition-[width,box-shadow] group-hover/sidebar:w-(--sidebar-width) group-hover/sidebar:px-3 group-hover/sidebar:shadow-xl group-has-[:focus-visible]/sidebar:w-(--sidebar-width) group-has-[:focus-visible]/sidebar:px-3 group-has-[:focus-visible]/sidebar:shadow-xl dark:bg-slate-950'
            : 'w-full px-3',
        ]}
      >
        <div
          class={[
            'flex gap-2',
            folded()
              ? 'flex-col items-center group-hover/sidebar:flex-row group-hover/sidebar:justify-between group-hover/sidebar:px-2 group-has-[:focus-visible]/sidebar:flex-row group-has-[:focus-visible]/sidebar:justify-between group-has-[:focus-visible]/sidebar:px-2'
              : 'items-center justify-between px-2',
          ]}
        >
          <Brand nameClass={folded() ? PEEK_NAME : undefined} />
          <button
            type="button"
            onClick={toggle}
            aria-expanded={folded() ? 'false' : 'true'}
            aria-label={
              folded() ? 'Expand the sidebar' : 'Collapse the sidebar'
            }
            title={folded() ? 'Expand the sidebar' : 'Collapse the sidebar'}
            class="shrink-0 rounded-md p-1.5 text-slate-500 hover:bg-slate-200/70 hover:text-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:text-slate-400 dark:hover:bg-slate-800/60 dark:hover:text-slate-100"
          >
            <SidebarIcon />
          </button>
        </div>

        <nav aria-label="Sections" class="mt-5 flex flex-col gap-0.5">
          <a
            href={paths()}
            aria-current={props.inGmail ? 'page' : undefined}
            class={linkClass}
          >
            <MailIcon />
            {label('Gmail')}
          </a>
          <a href={paths.notes} class={linkClass}>
            <NotesIcon />
            {label('Notes')}
          </a>
        </nav>

        <div class="mt-auto px-2 pt-4">
          {props.account(folded() ? PEEK_NAME : undefined)}
        </div>
      </div>

      <Show when={!folded()}>
        {/* The edge to drag. A focusable separator is the ARIA way to
            resize a pane, with its width as the value. */}
        {/* biome-ignore lint/a11y/useSemanticElements: an <hr> cannot take focus or be dragged */}
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize the sidebar"
          aria-valuemin={SIDEBAR_WIDTH.min}
          aria-valuemax={SIDEBAR_WIDTH.max}
          aria-valuenow={width()}
          tabindex="0"
          title="Drag to resize. Double-click to reset."
          onPointerDown={startDrag}
          onPointerMove={drag}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          onDblClick={() => resizeTo(SIDEBAR_WIDTH.initial)}
          onKeyDown={resizeByKey}
          class="absolute inset-y-0 -right-1 z-20 w-2 cursor-col-resize touch-none after:absolute after:inset-y-2 after:left-1/2 after:w-0.5 after:-translate-x-1/2 after:rounded-full after:transition-colors hover:after:bg-sky-600/60 focus-visible:outline-none focus-visible:after:bg-sky-700"
        />
      </Show>
    </aside>
  );
}
