import { createMemo } from 'solid-js';
import type { About, AboutSource } from '../context/about-context';

/**
 * Which releases are running, as reactive state with no markup. The API is
 * asked only once something reads `api`.
 */
export function createAbout(source: AboutSource): About {
  const api = createMemo(() => source.apiRelease(), { lazy: true });

  return { web: source.webRelease, api };
}
