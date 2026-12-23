import { paths } from '@app/routes/router';

/**
 * The Gyre logo and name, linking home. `nameClass` styles the name, for
 * example to keep it only for screen readers.
 */
export function Brand(props: { nameClass?: string }) {
  return (
    <a
      href={paths()}
      class="flex items-center gap-2 text-lg font-semibold tracking-tight"
    >
      {/* Navy on a light page, light blue on a dark one, following the
          chosen theme. Decorative: the name beside it says what it is. */}
      <img
        src="/logo.png"
        alt=""
        width="28"
        height="28"
        class="shrink-0 dark:hidden"
      />
      <img
        src="/logo-on-dark.png"
        alt=""
        width="28"
        height="28"
        class="hidden shrink-0 dark:block"
      />
      <span class={props.nameClass}>Gyre</span>
    </a>
  );
}
