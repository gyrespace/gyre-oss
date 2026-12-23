import { Errored, Loading, Show, useContext } from 'solid-js';
import { ReleaseHistory } from '../components/release-history';
import { ReleaseRow } from '../components/release-row';
import { ReloadHint } from '../components/reload-hint';
import { AboutContext } from '../context/about-context';
import { describeRelease, sameRelease } from '../core/release';
import { RELEASE_NOTES } from '../core/release-notes';

type AboutViewProps = {
  /** Load the page again. Defaults to the browser's reload. */
  onReload?: () => void;
};

/**
 * Which release of Gyre is running in this browser. The API's release is
 * only compared with it, to offer a reload after a deploy. Settings shows
 * it under its About tab.
 */
export function AboutView(props: AboutViewProps) {
  const about = useContext(AboutContext);

  if (!about) {
    throw new Error('AboutView must be inside AboutProvider');
  }

  const reload = () => (props.onReload ?? (() => window.location.reload()))();

  return (
    <section
      aria-labelledby="about-version"
      class="rounded-2xl border border-slate-200 bg-white px-5 py-4 shadow-sm dark:border-slate-800 dark:bg-slate-900"
    >
      <h2 id="about-version" class="text-sm font-medium">
        Version
      </h2>
      <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
        Which release of Gyre is running. Mention it when you report a problem.
      </p>

      <dl class="mt-3">
        <ReleaseRow name="Web app" value={describeRelease(about.web)} />
      </dl>

      {/* Every release's changes, newest first, this browser's marked. */}
      <ReleaseHistory releases={RELEASE_NOTES} current={about.web.version} />

      {/* The server's release is not listed, only compared: a page left
          open across a deploy offers to reload. */}
      <Errored fallback={null}>
        <Loading fallback={null}>
          <Show when={!sameRelease(about.web, about.api())}>
            <ReloadHint onReload={reload} />
          </Show>
        </Loading>
      </Errored>
    </section>
  );
}
