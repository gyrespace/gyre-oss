/** One release of a part of Gyre: its version and, when known, its commit. */
export type Release = {
  /** The version, such as `0.1.0`. */
  version: string;
  /** The short commit hash it was built from, or `null` when not known. */
  commit: string | null;
};

/**
 * How a release is shown: only its version, such as `0.1.0`. The commit
 * is kept for comparing releases, not shown.
 */
export function describeRelease(release: Release): string {
  return release.version;
}

/**
 * Whether the web app and the API come from the same release. When both
 * know their commit the commits decide; otherwise only the versions can.
 */
export function sameRelease(web: Release, api: Release): boolean {
  if (web.commit !== null && api.commit !== null) {
    return web.commit === api.commit;
  }
  return web.version === api.version;
}
