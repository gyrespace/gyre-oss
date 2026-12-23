import { type Accessor, createContext } from 'solid-js';
import type { Release } from '../core/release';

/**
 * What the about feature needs from the outside world.
 *
 * `queries/api-about-source.ts` implements it with the values baked into the
 * bundle and the API; tests pass an in-memory fake.
 */
export type AboutSource = {
  /** The release of the web app running in this browser. */
  readonly webRelease: Release;
  /** Ask the API which release it is running. */
  apiRelease(): Promise<Release>;
};

/**
 * Which releases are running. `api` is not ready until the API answers, so
 * read it under a `<Loading>` boundary; a failure reaches `<Errored>`.
 */
export type About = {
  /** The web app's release. */
  readonly web: Release;
  /** The API's release. */
  api: Accessor<Release>;
};

export const AboutContext = createContext<About>();
