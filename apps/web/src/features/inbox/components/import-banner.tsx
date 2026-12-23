import { Match, Show, Switch } from 'solid-js';
import { countLabel, type ImportState, progressLabel } from '../core/email';

type ImportBannerProps = {
  /** Where the import stands. */
  import: ImportState;
  /**
   * Where to send the browser to import again. Importing happens at sign-in,
   * when Google hands over access to the mailbox, so this is the sign-in
   * address: a full page navigation.
   */
  reconnectUrl: string;
  /**
   * Whether to show how the import is coming along: the line while it
   * runs, and how many emails are imported. The app shows them only in a
   * development build; in production mail simply appears as it is copied,
   * and only what needs the person (paused, failed, no access) is said.
   */
  showProgress: boolean;
};

const linkClass =
  'font-medium text-sky-700 underline underline-offset-4 dark:text-sky-400';

const emails = (count: number) => (count === 1 ? 'email' : 'emails');

/** One line about the import: what is happening, or what to do next. */
export function ImportBanner(props: ImportBannerProps) {
  // `target` opts each link out of the client-side router.
  const reconnect = (label: string) => (
    <a href={props.reconnectUrl} target="_self" class={linkClass}>
      {label}
    </a>
  );

  return (
    <div class="text-sm text-slate-600 dark:text-slate-400">
      <Switch>
        <Match
          when={
            props.showProgress &&
            props.import.status === 'running' &&
            props.import
          }
        >
          {(running) => (
            <p role="status">
              Importing your inbox from Gmail…{' '}
              {progressLabel(running().storedCount, running().inboxTotal)} so
              far. The newest mail is already here.
            </p>
          )}
        </Match>

        <Match when={props.import.status === 'paused' && props.import}>
          {(paused) => (
            <p role="status">
              <Show
                when={props.showProgress}
                fallback="Part of your inbox is imported."
              >
                Imported{' '}
                {progressLabel(paused().storedCount, paused().inboxTotal)}{' '}
                {emails(paused().storedCount)}.
              </Show>{' '}
              The rest waits until Gmail is connected again.{' '}
              {reconnect('Continue importing')}
            </p>
          )}
        </Match>

        <Match when={props.import.status === 'access_not_granted'}>
          <p role="alert">
            Gyre was not given access to your Gmail, so there is no mail to
            show. {reconnect('Allow access')}
          </p>
        </Match>

        <Match when={props.import.status === 'failed' && props.import}>
          {(failed) => (
            <p role="alert">
              The import stopped after {countLabel(failed().storedCount)}{' '}
              {emails(failed().storedCount)}. {reconnect('Try again')}
            </p>
          )}
        </Match>

        <Match when={props.import.status === 'never_run'}>
          <p>No mail has been imported yet. {reconnect('Import from Gmail')}</p>
        </Match>

        {/* A finished import says nothing: there is nothing to do. */}
      </Switch>
    </div>
  );
}
