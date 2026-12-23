import {
  type Accessor,
  action,
  createOptimistic,
  createSignal,
} from 'solid-js';
import type { InboxSource } from '../context/inbox-context';
import type { MailView } from '../core/email';

/** What the buttons above the list do to the ticked rows. */
export type RowChange = 'read' | 'unread' | 'trash';

const messageOf = (error: unknown) =>
  error instanceof Error ? error.message : 'Something went wrong.';

/**
 * Marking rows of the mail list as read or unread, moving them to Trash, and starring them:
 * reactive state with no markup.
 *
 * `mark` and `star` never reject: `mark` resolves `true` once Gmail has
 * accepted, and either records in `problem` why it did not, until the next
 * try or another `view`. `reload` asks for the list again.
 */
export function createMarking(
  source: InboxSource,
  view: Accessor<MailView>,
  reload: () => void
) {
  // True only while `mark` runs: optimistic writes revert when it settles.
  const [marking, setMarking] = createOptimistic(false);
  const [problem, setProblem] = createSignal<string | null>(() => {
    view();
    return null;
  });

  const mark = action(async function* (ids: string[], change: RowChange) {
    setMarking(true);
    setProblem(null);

    let failure: string | null = null;

    try {
      if (change === 'trash') {
        await source.trash(ids);
      } else if (change === 'unread') {
        await source.markUnread(ids);
      } else {
        await source.markConversationsRead(ids);
      }
    } catch (error) {
      failure = messageOf(error);
    }

    // `yield` re-enters the action's transaction after an await.
    yield;
    setProblem(failure);
    return failure === null;
  });

  // Stars shown before Gmail has answered, by row. They give way to the
  // list itself once it has been asked for again, or when Gmail refuses.
  const [starring, setStarring] = createOptimistic<
    ReadonlyMap<string, boolean>
  >(new Map());

  const star = action(async function* (id: string, starred: boolean) {
    setStarring((current) => new Map(current).set(id, starred));
    setProblem(null);

    let failure: string | null = null;

    try {
      await (starred ? source.star([id]) : source.unstar([id]));
    } catch (error) {
      failure = messageOf(error);
    }

    yield;
    setProblem(failure);
    reload();
  });

  return { marking, problem, mark, starring, star };
}
