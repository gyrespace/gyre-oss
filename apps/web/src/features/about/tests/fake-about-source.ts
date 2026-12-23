import type { AboutSource } from '../context/about-context';
import type { Release } from '../core/release';

/**
 * An about source held in memory. `api` is what the API answers; an
 * `Error` makes the question fail with it.
 */
export function createFakeAboutSource(
  web: Release,
  api: Release | Error
): AboutSource {
  return {
    webRelease: web,
    async apiRelease() {
      if (api instanceof Error) {
        throw api;
      }
      return api;
    },
  };
}
