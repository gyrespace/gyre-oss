import { createMemo, onSettled, refresh } from 'solid-js';
import type { InboxSource } from '../context/inbox-context';

/** How often the folder counts are asked for again. */
const POLL_INTERVAL_MS = 10_000;

/**
 * The folder menu's entries as reactive state, with no markup: the folders
 * and the person's labels. Read them under a `<Loading>` boundary. The counts are asked for again
 * every `pollIntervalMs` while the page is visible, so they follow new mail
 * and the import.
 */
export function createFolders(
  source: InboxSource,
  pollIntervalMs = POLL_INTERVAL_MS
) {
  const folders = createMemo(() => source.folders());
  const labels = createMemo(() => source.labels());

  onSettled(() => {
    const timer = setInterval(() => {
      if (document.visibilityState !== 'hidden') {
        refresh(folders);
        refresh(labels);
      }
    }, pollIntervalMs);

    return () => clearInterval(timer);
  });

  return { folders, labels };
}
