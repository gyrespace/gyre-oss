/**
 * What the browser hands the desktop app after a sign-in the app started.
 *
 * The API ends that sign-in on `/desktop/signed-in`, with the result after
 * the `#` (so it never reaches a server or a log): a one-time code, or why
 * it failed. This page passes it on to the app on a `gyre://` address. The
 * code is useless without the verifier only the app holds.
 */
export type HandBack =
  | { readonly kind: 'code'; readonly code: string }
  | { readonly kind: 'error'; readonly reason: 'failed' | 'unverified' };

/** The shape of the API's codes: 43 base64url characters. */
const CODE = /^[A-Za-z0-9_-]{43}$/;

/**
 * Read the hand-back from the page's `#…`. `null` when there is none, or it
 * is not one the API wrote.
 */
export function handBackFrom(hash: string): HandBack | null {
  const params = new URLSearchParams(hash.replace(/^#/, ''));

  const code = params.get('code');
  if (code !== null) return CODE.test(code) ? { kind: 'code', code } : null;

  const error = params.get('error');
  if (error === 'failed' || error === 'unverified') {
    return { kind: 'error', reason: error };
  }
  return null;
}

/** The address that hands `handBack` to the desktop app. */
export function appAddress(handBack: HandBack): string {
  return handBack.kind === 'code'
    ? `gyre://signed-in?code=${handBack.code}`
    : `gyre://signed-in?error=${handBack.reason}`;
}
