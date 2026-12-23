import { AboutProvider } from '@app/features/about/about';
import { RequireUser } from '@app/features/auth/views/require-user';
import { MailAccessProvider } from '@app/features/mail-access/mail-access';
import { paths } from '@app/routes/router';
import { useLocation, useNavigate, useParams } from '@solidjs/router';
import { onSettled } from 'solid-js';
import { FORMER_PAGES, type SettingsTab, tabFor } from './core/settings';
import { SettingsView } from './views/settings-view';

/** The address of a settings tab. */
export function settingsHref(tab: SettingsTab): string {
  return String(paths.settings(tab));
}

/**
 * The settings page, as the app mounts it at `/settings/:tab?`. The former
 * `/profile` and `/appearance` pages land here too, and are moved to their
 * tab's own address.
 */
export default function Settings() {
  const params = useParams(paths.settings);
  const location = useLocation();
  const navigate = useNavigate();
  const tab = () => tabFor(params.tab, location.pathname);

  onSettled(() => {
    if (location.pathname in FORMER_PAGES) {
      navigate(settingsHref(tab()), { replace: true });
    }
  });

  return (
    <RequireUser>
      {/* Inside RequireUser: the API answers which release it runs only
          to a signed-in person, and asks only once About is opened. */}
      <AboutProvider>
        <MailAccessProvider>
          <SettingsView
            tab={tab()}
            tabHref={settingsHref}
            backHref={String(paths())}
          />
        </MailAccessProvider>
      </AboutProvider>
    </RequireUser>
  );
}
