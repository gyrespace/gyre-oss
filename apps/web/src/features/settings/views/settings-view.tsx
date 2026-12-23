import {
  BackIcon,
  ContrastIcon,
  InfoIcon,
  UserIcon,
} from '@app/components/app/icons';
import { AboutView } from '@app/features/about/views/about-view';
import { AppearanceView } from '@app/features/appearance/views/appearance-view';
import { SessionContext } from '@app/features/auth/context/session-context';
import { AccountView } from '@app/features/auth/views/profile-view';
import { MailAccessView } from '@app/features/mail-access/views/mail-access-view';
import { For, Match, Switch, useContext } from 'solid-js';
import { SETTINGS_TABS, type SettingsTab } from '../core/settings';

type SettingsViewProps = {
  /** The tab shown. */
  tab: SettingsTab;
  /** The address of a tab. */
  tabHref: (tab: SettingsTab) => string;
  /** Where the way back out of settings goes. */
  backHref: string;
};

const ICONS: Record<SettingsTab, typeof UserIcon> = {
  account: UserIcon,
  appearance: ContrastIcon,
  about: InfoIcon,
};

const tabClass =
  'flex shrink-0 items-center gap-2.5 rounded-md px-3 py-1.5 text-sm text-slate-700 hover:bg-slate-200/70 aria-[current=page]:bg-slate-200/80 aria-[current=page]:font-medium aria-[current=page]:text-slate-900 dark:text-slate-300 dark:hover:bg-slate-800/60 dark:aria-[current=page]:bg-slate-800 dark:aria-[current=page]:text-slate-100';

/**
 * The settings page, a page of its own: its sections down the side in
 * place of the app's, each with its own address, and the one chosen
 * beside them as a column of cards. On a narrow screen the sections are a
 * row above it.
 */
export function SettingsView(props: SettingsViewProps) {
  const session = useContext(SessionContext);
  const name = () =>
    SETTINGS_TABS.find((entry) => entry.tab === props.tab)?.name ?? '';

  return (
    <div class="flex h-full min-h-0 flex-col bg-slate-100 md:flex-row dark:bg-slate-950">
      <aside class="relative shrink-0 border-b border-slate-200 px-3 py-3 md:w-60 md:overflow-y-auto md:border-b-0 md:py-4 dark:border-slate-800">
        <a
          href={props.backHref}
          aria-label="Back to Gyre"
          class="flex items-center gap-1.5 rounded-md px-2 py-1 font-semibold hover:bg-slate-200/70 dark:hover:bg-slate-800/60"
        >
          <BackIcon />
          <span aria-hidden="true">Settings</span>
        </a>

        <p class="mt-4 hidden px-3 text-xs font-medium text-slate-500 md:block dark:text-slate-400">
          Personal
        </p>
        <nav
          aria-label="Settings"
          class="mt-2 flex gap-1 overflow-x-auto md:mt-1 md:flex-col md:overflow-visible"
        >
          <For each={SETTINGS_TABS}>
            {(entry) => {
              const TabIcon = ICONS[entry.tab];
              return (
                <a
                  href={props.tabHref(entry.tab)}
                  aria-current={entry.tab === props.tab ? 'page' : undefined}
                  class={tabClass}
                >
                  <TabIcon class="size-4 text-slate-500 dark:text-slate-400" />
                  {entry.name}
                </a>
              );
            }}
          </For>
        </nav>
      </aside>

      {/* `relative` keeps positioned content inside this scrolling panel. */}
      <main class="relative min-h-0 min-w-0 flex-1 overflow-y-auto bg-white md:my-2 md:mr-2 md:rounded-xl md:border md:border-slate-200/80 md:shadow-sm dark:bg-slate-900 dark:md:border-slate-800">
        <div class="mx-auto w-full max-w-3xl px-5 py-8 md:px-8 md:py-10">
          <h1 class="mb-6 text-2xl font-semibold">{name()}</h1>
          <Switch>
            <Match when={props.tab === 'account'}>
              <AccountView>
                <div class="mt-6">
                  <MailAccessView signInUrl={session.signInUrl} />
                </div>
              </AccountView>
            </Match>
            <Match when={props.tab === 'appearance'}>
              <AppearanceView />
            </Match>
            <Match when={props.tab === 'about'}>
              <AboutView />
            </Match>
          </Switch>
        </div>
      </main>
    </div>
  );
}
