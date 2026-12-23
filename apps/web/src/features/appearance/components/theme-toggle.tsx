import { Show, useContext } from 'solid-js';
import { AppearanceContext } from '../context/appearance-context';

const SUN =
  'M12 4V2m0 20v-2m8-8h2M2 12h2m13.66-5.66 1.41-1.41M4.93 19.07l1.41-1.41m0-11.32L4.93 4.93m14.14 14.14-1.41-1.41M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z';
const MOON = 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z';

/**
 * One button between light and dark. It shows what a click switches to:
 * a sun on a dark page, a moon on a light one. The choice is the same one
 * Settings › Appearance makes, kept in this browser.
 */
export function ThemeToggle() {
  const appearance = useContext(AppearanceContext);
  const dark = () => appearance.theme() === 'dark';
  const label = () => (dark() ? 'Switch to light mode' : 'Switch to dark mode');

  return (
    <button
      type="button"
      onClick={() => appearance.setAppearance(dark() ? 'light' : 'dark')}
      aria-label={label()}
      title={label()}
      class="rounded-full p-2 text-slate-600 hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:text-slate-300 dark:hover:bg-slate-800 dark:hover:text-slate-100"
    >
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        stroke-width="1.75"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
        class="size-5"
      >
        <Show when={dark()} fallback={<path d={MOON} />}>
          <path d={SUN} />
        </Show>
      </svg>
    </button>
  );
}
