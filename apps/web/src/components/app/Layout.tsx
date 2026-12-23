import { ThemeToggle } from '@app/features/appearance/components/theme-toggle';
import { SessionContext } from '@app/features/auth/context/session-context';
import { SessionMenu } from '@app/features/auth/views/session-menu';
import { ContactLink, LegalLinks } from '@app/features/legal/legal-links';
import { paths } from '@app/routes/router';
import { useLocation } from '@solidjs/router';
import {
  Errored,
  Loading,
  type ParentComponent,
  Show,
  useContext,
} from 'solid-js';
import { Brand } from './brand';
import { LoadingIndicator } from './loading';
import { Sidebar } from './sidebar';

const topLinkClass =
  'rounded-md px-2 py-1 text-sm text-slate-600 aria-[current=page]:bg-slate-200/80 aria-[current=page]:font-medium aria-[current=page]:text-slate-900 dark:text-slate-400 dark:aria-[current=page]:bg-slate-800 dark:aria-[current=page]:text-slate-100';

/** What a page shows when it fails to render. */
function PageError(props: { reset: () => void }) {
  return (
    <div role="alert" class="py-16 text-center">
      <p class="font-medium">Something went wrong.</p>
      <button
        type="button"
        onClick={() => props.reset()}
        class="mt-4 rounded-md border border-slate-300 px-3 py-1.5 text-sm font-medium hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800"
      >
        Try again
      </button>
    </div>
  );
}

/** The selected page, with its own error and loading boundaries. */
const Page: ParentComponent = (props) => (
  <Errored fallback={(_error, reset) => <PageError reset={reset} />}>
    <Loading fallback={<LoadingIndicator />}>{props.children}</Loading>
  </Errored>
);

/**
 * Page chrome shared by every route.
 *
 * Signed in: a sidebar with the app's sections (Gmail, Notes) and the
 * account menu on a gray page, and the selected section beside it in a
 * lighter panel with rounded corners. On a narrow screen the sidebar folds
 * into a bar across the top and the panel fills the screen. Signed out: the logo above the
 * page, which is the sign-in card.
 */
export const Layout: ParentComponent = (props) => {
  const session = useContext(SessionContext);
  const location = useLocation();
  // Every Gmail page (its folders and labels, an opened email, writing one)
  // is under
  // the one Gmail link, which the router alone would mark only on `/`.
  const inGmail = () => {
    const path = location.pathname;
    return (
      path === '/' ||
      path.startsWith('/mail/') ||
      path.startsWith('/label/') ||
      path.startsWith('/emails/') ||
      path === '/compose'
    );
  };

  // Settings is a page of its own, with its own sections down the side in
  // place of the app's. The former settings pages land there too.
  const inSettings = () => {
    const path = location.pathname;
    return (
      path === '/settings' ||
      path.startsWith('/settings/') ||
      path === '/profile' ||
      path === '/appearance'
    );
  };

  return (
    // Until the server says who is signed in, say that something is coming
    // rather than showing a blank page.
    <Loading fallback={<LoadingIndicator fullScreen />}>
      <Show
        when={session.user()}
        fallback={
          <div class="mx-auto flex min-h-dvh max-w-5xl flex-col px-4 sm:px-6">
            <header class="flex items-center justify-between gap-3 py-6">
              <Brand />
              <ThemeToggle />
            </header>
            <main class="flex-1 pb-8">
              <Page>{props.children}</Page>
            </main>
            <footer class="flex flex-wrap items-center justify-between gap-3 pb-6">
              <LegalLinks />
              <ContactLink />
            </footer>
          </div>
        }
      >
        {/* Exactly one screen: the page itself never scrolls; each pane
            scrolls inside it. */}
        <Show
          when={!inSettings()}
          fallback={
            <div class="h-dvh overflow-hidden">
              <Page>{props.children}</Page>
            </div>
          }
        >
          <div class="flex h-dvh overflow-hidden bg-slate-100 dark:bg-slate-950">
            <Sidebar
              inGmail={inGmail()}
              account={(nameClass) => (
                <SessionMenu
                  settingsHref={String(paths.settings())}
                  placement="above"
                  showFirstName
                  firstNameClass={nameClass}
                />
              )}
            />

            <div class="flex min-w-0 flex-1 flex-col md:py-2 md:pr-2">
              <header class="flex items-center justify-between gap-3 border-b border-slate-200 px-4 py-3 md:hidden dark:border-slate-800">
                <Brand />
                <nav aria-label="Sections" class="flex items-center gap-1">
                  <a
                    href={paths()}
                    aria-current={inGmail() ? 'page' : undefined}
                    class={topLinkClass}
                  >
                    Gmail
                  </a>
                  <a href={paths.notes} class={topLinkClass}>
                    Notes
                  </a>
                </nav>
                <SessionMenu settingsHref={String(paths.settings())} />
              </header>

              {/* The panel: lighter than the page, with rounded corners.
                `relative` keeps positioned content (screen-reader text
                among it) inside the scrolling panel rather than the page. */}
              <main class="relative min-h-0 flex-1 overflow-y-auto bg-white md:rounded-xl md:border md:border-slate-200/80 md:shadow-sm dark:bg-slate-900 dark:md:border-slate-800">
                <Page>{props.children}</Page>
              </main>
            </div>
          </div>
        </Show>
      </Show>
    </Loading>
  );
};
