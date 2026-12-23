type ReloadHintProps = {
  /** Load the page again. */
  onReload: () => void;
};

/**
 * Says the page and the API come from different releases, which usually
 * means the page was loaded before an update.
 */
export function ReloadHint(props: ReloadHintProps) {
  return (
    <div
      role="status"
      class="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
    >
      <p>This page is from a different release than the server.</p>
      <button
        type="button"
        onClick={() => props.onReload()}
        class="rounded-md px-2 py-1 font-medium hover:bg-amber-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:hover:bg-amber-900/40"
      >
        Reload
      </button>
    </div>
  );
}
