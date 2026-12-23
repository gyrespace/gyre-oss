import { Layout } from '@app/components/app/Layout';
import { AppearanceProvider } from '@app/features/appearance/appearance';
import { SessionProvider } from '@app/features/auth/auth';
import { Router } from './router';

/**
 * The app: the router instance, one appearance and one session for the
 * whole page, and the layout that stays mounted.
 */
export function Root() {
  return (
    <Router>
      {(props) => (
        <AppearanceProvider>
          <SessionProvider>
            <Layout>{props.children}</Layout>
          </SessionProvider>
        </AppearanceProvider>
      )}
    </Router>
  );
}
