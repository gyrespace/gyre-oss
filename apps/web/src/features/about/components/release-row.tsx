type ReleaseRowProps = {
  /** Which part of Gyre the row is about. */
  name: string;
  /** Its release, or what is known about it. */
  value: string;
  /** Show the value as a status rather than a version. */
  muted?: boolean;
};

/** One line of the About card: a part of Gyre and the release it runs. */
export function ReleaseRow(props: ReleaseRowProps) {
  return (
    <div class="flex items-baseline justify-between gap-4 py-2">
      <dt class="text-sm text-slate-600 dark:text-slate-400">{props.name}</dt>
      <dd
        class={
          props.muted
            ? 'text-sm text-slate-500 dark:text-slate-400'
            : 'font-mono text-sm text-slate-900 dark:text-slate-100'
        }
      >
        {props.value}
      </dd>
    </div>
  );
}
