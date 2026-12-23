import { toApiError } from '@app/lib/service-clients/api-service/api-error';
import {
  getVersion,
  type VersionResponse,
} from '@app/lib/service-clients/api-service/generated';
import type { AboutSource } from '../context/about-context';
import type { Release } from '../core/release';

/** Translate the API's wire shape into the feature's vocabulary. */
export function decodeRelease(wire: VersionResponse): Release {
  return { version: wire.version, commit: wire.commit ?? null };
}

/** The about source the running app uses: the bundle and the HTTP API. */
export const apiAboutSource: AboutSource = {
  webRelease: { version: __APP_VERSION__, commit: __APP_COMMIT__ },

  async apiRelease() {
    const { data, error } = await getVersion();

    if (data === undefined) {
      throw toApiError(error);
    }

    return decodeRelease(data);
  },
};
