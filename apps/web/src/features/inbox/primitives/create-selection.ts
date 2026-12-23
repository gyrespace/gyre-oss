import { type Accessor, createSignal } from 'solid-js';
import type { MailView } from '../core/email';

/**
 * Which rows of the mail list are ticked, by the id of the conversation's
 * newest email. It outlives the list's refreshes and starts empty again
 * whenever `view` changes.
 */
export function createSelection(view: Accessor<MailView>) {
  const [selected, setSelected] = createSignal<ReadonlySet<string>>(() => {
    view();
    return new Set<string>();
  });

  /** Tick or untick one row. */
  const select = (id: string, ticked: boolean) => {
    setSelected((current) => {
      const next = new Set(current);
      if (ticked) {
        next.add(id);
      } else {
        next.delete(id);
      }
      return next;
    });
  };

  /** Tick these rows and untick any others. */
  const selectOnly = (ids: readonly string[]) => {
    setSelected(new Set(ids));
  };

  return { selected, select, selectOnly };
}
