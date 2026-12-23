import { StarIcon } from '@app/components/app/icons';
import { createMemo, For, Show } from 'solid-js';
import {
  type Conversation,
  receivedLabel,
  recipientsLabel,
  sendersLabel,
  subjectLabel,
} from '../core/email';
import type { RowChange } from '../primitives/create-marking';
import { type Selection, SelectMenu } from './select-menu';

type EmailListProps = {
  /** Conversations to show, newest first. */
  conversations: readonly Conversation[];
  /** The current time, for how dates are shortened. */
  now: Date;
  /** The address of the page that opens the email with this id. */
  emailHref: (id: string) => string;
  /** Name who each email went to instead of who sent it (Sent, Drafts). */
  showRecipients?: boolean;
  /** The ids of the ticked rows, each its newest email's. */
  selected: ReadonlySet<string>;
  /** A row was ticked or unticked. */
  onSelect: (id: string, ticked: boolean) => void;
  /** These rows were ticked at once, and any others unticked. */
  onSelectOnly: (ids: readonly string[]) => void;
  /** The ticked rows with these ids are to be changed. */
  onMark: (ids: string[], change: RowChange) => void;
  /** Whether rows are being marked right now. */
  marking: boolean;
  /** Whether this is the Trash, whose mail cannot be deleted again. */
  inTrash: boolean;
  /** A row's star was clicked: star it, or take the star off. */
  onStar: (id: string, starred: boolean) => void;
};

const markClass =
  'rounded-md px-2 py-1 font-medium whitespace-nowrap text-slate-900 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-50 disabled:hover:bg-transparent dark:text-slate-100 dark:hover:bg-slate-800';

/**
 * Conversations as one dense list, newest first: one line each with who is
 * in it and how many messages, the newest message's subject, and its
 * date. Each line opens the conversation, and has before it a
 * checkbox to select it and a star; one above them all selects every line listed, and its
 * menu only some of them, as in Gmail. Beside them, the selected lines can be marked as read or unread, or moved to Trash. It renders what
 * it is given.
 */
export function EmailList(props: EmailListProps) {
  const ids = createMemo(() => props.conversations.map((c) => c.latest.id));
  // Of the rows listed: a ticked one may have left the list since.
  const chosen = createMemo(() =>
    props.conversations.filter((c) => props.selected.has(c.latest.id))
  );
  const count = () => chosen().length;
  const mark = (change: RowChange) =>
    props.onMark(
      chosen().map((c) => c.latest.id),
      change
    );
  const choose = (selection: Selection) =>
    props.onSelectOnly(
      props.conversations
        .filter(
          (c) =>
            ({
              all: true,
              read: !c.unread,
              unread: c.unread,
              starred: c.starred,
              unstarred: !c.starred,
            })[selection]
        )
        .map((c) => c.latest.id)
    );
  const all = () => count() > 0 && count() === ids().length;

  return (
    <>
      <div class="flex flex-wrap items-center border-b border-slate-200 text-sm text-slate-600 dark:border-slate-800 dark:text-slate-400">
        <SelectMenu onChoose={choose}>
          <label class="flex h-10 cursor-pointer items-center">
            <span class="flex size-10 shrink-0 items-center justify-center">
              <input
                type="checkbox"
                checked={all()}
                // Some but not all: a dash, and a click clears them, as in Gmail.
                prop:indeterminate={count() > 0 && !all()}
                onChange={(event) => {
                  const selectAll = count() === 0;
                  // Clicking a dash ticks the box by itself; it must not.
                  event.currentTarget.checked = selectAll;
                  props.onSelectOnly(selectAll ? ids() : []);
                }}
                aria-label="Select all"
                title="Select all"
                class="size-4 cursor-pointer accent-sky-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700"
              />
            </span>
          </label>
        </SelectMenu>
        <Show when={count() > 0}>
          <div class="flex h-10 items-center gap-1 px-2">
            <button
              type="button"
              onClick={() => mark('read')}
              disabled={props.marking || !chosen().some((c) => c.unread)}
              aria-label="Mark as read"
              title="Mark as read"
              class={markClass}
            >
              Read
            </button>
            <button
              type="button"
              onClick={() => mark('unread')}
              disabled={props.marking || !chosen().some((c) => !c.unread)}
              aria-label="Mark as unread"
              title="Mark as unread"
              class={markClass}
            >
              Unread
            </button>
            {/* To Trash, where Gmail keeps it about 30 days. */}
            <Show when={!props.inTrash}>
              <button
                type="button"
                onClick={() => mark('trash')}
                disabled={props.marking}
                aria-label="Delete: move to Trash"
                title="Move to Trash"
                class={markClass}
              >
                Delete
              </button>
            </Show>
          </div>
        </Show>
        <span role="status">
          <Show when={count() > 0}>{count().toLocaleString()} selected</Show>
        </span>
      </div>
      <ul class="pt-2">
        {/* Keyed by id: a refreshed inbox brings new objects for the same
          mail, and only rows whose email changed should be redrawn. */}
        <For each={props.conversations} keyed={(c) => c.latest.id}>
          {(conversation) => (
            <li
              class={[
                'flex items-center rounded-md',
                props.selected.has(conversation().latest.id)
                  ? 'bg-sky-100 dark:bg-sky-900/40'
                  : 'hover:bg-slate-100 dark:hover:bg-slate-800/60',
              ]}
            >
              {/* Beside the link, not in it, so ticking never opens the
                email. The label makes the whole square clickable. */}
              <label class="flex size-10 shrink-0 cursor-pointer items-center justify-center">
                <input
                  type="checkbox"
                  checked={props.selected.has(conversation().latest.id)}
                  onChange={(event) =>
                    props.onSelect(
                      conversation().latest.id,
                      event.currentTarget.checked
                    )
                  }
                  aria-label={`Select ${subjectLabel(conversation().latest)}, ${
                    props.showRecipients
                      ? recipientsLabel(conversation().latest)
                      : sendersLabel(conversation())
                  }`}
                  class="size-4 cursor-pointer accent-sky-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700"
                />
              </label>

              <button
                type="button"
                onClick={() =>
                  props.onStar(
                    conversation().latest.id,
                    !conversation().starred
                  )
                }
                aria-label={`${conversation().starred ? 'Unstar' : 'Star'} ${subjectLabel(conversation().latest)}`}
                title={conversation().starred ? 'Starred' : 'Not starred'}
                class={[
                  '-ml-2 flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-md focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-sky-700',
                  conversation().starred
                    ? 'text-amber-500 dark:text-amber-400'
                    : 'text-slate-400 hover:text-slate-700 dark:text-slate-500 dark:hover:text-slate-200',
                ]}
              >
                <StarIcon filled={conversation().starred} />
              </button>

              <a
                href={props.emailHref(conversation().latest.id)}
                class="flex h-10 min-w-0 flex-1 items-center gap-3 rounded-md pr-4 pl-1 text-sm focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-sky-700"
              >
                <span
                  class={[
                    'size-2 shrink-0 rounded-full',
                    { 'bg-sky-600': conversation().unread },
                  ]}
                  aria-hidden="true"
                />

                <span
                  class={[
                    'flex w-28 shrink-0 items-baseline gap-1.5 sm:w-44',
                    {
                      'font-semibold text-slate-900 dark:text-slate-100':
                        conversation().unread,
                      'text-slate-700 dark:text-slate-300':
                        !conversation().unread,
                    },
                  ]}
                  title={
                    props.showRecipients
                      ? conversation().latest.recipients
                      : conversation().senders.join(', ')
                  }
                >
                  <span class="truncate">
                    {props.showRecipients
                      ? recipientsLabel(conversation().latest)
                      : sendersLabel(conversation())}
                  </span>
                  <Show when={conversation().count > 1}>
                    <span class="shrink-0 text-xs font-normal text-slate-500 dark:text-slate-400">
                      {conversation().count}
                      <span class="sr-only"> messages</span>
                    </span>
                  </Show>
                  {conversation().unread && (
                    <span class="sr-only"> (unread)</span>
                  )}
                </span>

                <span class="min-w-0 flex-1 truncate">
                  <span
                    class={{
                      'font-semibold': conversation().unread,
                      'font-medium': !conversation().unread,
                    }}
                  >
                    {subjectLabel(conversation().latest)}
                  </span>
                </span>

                <time
                  datetime={conversation().latest.receivedAt.toISOString()}
                  class="w-16 shrink-0 text-right text-xs text-slate-500 dark:text-slate-400"
                >
                  {receivedLabel(conversation().latest.receivedAt, props.now)}
                </time>
              </a>
            </li>
          )}
        </For>
      </ul>
    </>
  );
}
