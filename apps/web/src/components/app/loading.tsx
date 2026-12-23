type LoadingIndicatorProps = {
  /** What is being loaded, as the person reads it. "Loading…" when not said. */
  label?: string;
  /** Fill the screen, for the app's first moments; otherwise fill the area. */
  fullScreen?: boolean;
};

/**
 * A spinner and a line of text, centred, for whatever is still on its way.
 * Announced politely to screen readers; the spinner itself is decoration.
 */
export function LoadingIndicator(props: LoadingIndicatorProps) {
  return (
    <div
      role="status"
      class={[
        'flex flex-col items-center justify-center gap-3 text-sm text-slate-500 dark:text-slate-400',
        props.fullScreen ? 'min-h-dvh' : 'py-16',
      ]}
    >
      <span
        aria-hidden="true"
        class="size-6 animate-spin rounded-full border-2 border-slate-300 border-t-sky-700 motion-reduce:animate-none dark:border-slate-700 dark:border-t-sky-400"
      />
      <span>{props.label ?? 'Loading…'}</span>
    </div>
  );
}
