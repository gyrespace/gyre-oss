import { useContext } from 'solid-js';
import { AppearanceContext } from '../context/appearance-context';
import type { Appearance } from '../core/appearance';

const choices: readonly { value: Appearance; label: string }[] = [
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
];

/**
 * How Gyre looks in this browser: light or dark. Settings shows it under
 * its Appearance tab.
 */
export function AppearanceView() {
  const appearance = useContext(AppearanceContext);

  if (!appearance) {
    throw new Error('AppearanceView must be inside AppearanceProvider');
  }

  const selected = (value: Appearance) =>
    appearance.appearance() === value ||
    (appearance.appearance() === 'system' &&
      document.documentElement.dataset.theme === value);

  return (
    <fieldset class="flex flex-wrap items-center justify-between gap-6 rounded-2xl border border-slate-200 bg-white px-5 py-4 shadow-sm dark:border-slate-800 dark:bg-slate-900">
      <legend class="sr-only">Theme</legend>
      <div aria-hidden="true">
        <p class="text-sm font-medium">Theme</p>
        <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
          Choose how Gyre looks in this browser.
        </p>
      </div>
      <div class="flex gap-1 rounded-full border border-slate-300 p-1 dark:border-slate-700">
        {choices.map((choice) => (
          <label class="cursor-pointer rounded-full px-3 py-1 text-sm has-[:checked]:bg-sky-700 has-[:checked]:text-white has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-sky-700">
            <input
              type="radio"
              name="appearance"
              value={choice.value}
              checked={selected(choice.value)}
              onChange={() => appearance.setAppearance(choice.value)}
              class="sr-only"
            />
            {choice.label}
          </label>
        ))}
      </div>
    </fieldset>
  );
}
