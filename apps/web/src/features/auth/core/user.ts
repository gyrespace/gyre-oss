/** The signed-in person. */
export type User = {
  readonly id: string;
  readonly email: string;
  readonly name: string;
  /** Where the profile picture is, or `null` when there is none. */
  readonly avatarUrl: string | null;
};

/**
 * Why the last sign-in attempt did not work: `unverified` when Google has not
 * verified the account's email address, `failed` for everything else.
 */
export type SignInFailure = 'failed' | 'unverified';

/**
 * Read the outcome the API leaves in the address after a sign-in that did
 * not work (`?signin=failed`). `null` when there is none.
 */
export function signInFailureFrom(search: string): SignInFailure | null {
  const outcome = new URLSearchParams(search).get('signin');

  if (outcome === 'failed' || outcome === 'unverified') {
    return outcome;
  }

  return null;
}

/** What to tell the person about a failed sign-in. */
export function describeSignInFailure(failure: SignInFailure): string {
  if (failure === 'unverified') {
    return 'Google has not verified that account’s email address. Verify it with Google, then try again.';
  }

  return 'Sign-in did not complete. Try again.';
}

/** The longest display name the API accepts, in characters. */
export const MAX_NAME_CHARS = 100;

/**
 * What is wrong with a display name before it is sent, or `null`. The API
 * checks again, and more strictly; this catches the common mistakes early.
 */
export function nameProblem(name: string): string | null {
  const trimmed = name.trim();

  if (trimmed === '') {
    return 'Enter a name.';
  }

  if ([...trimmed].length > MAX_NAME_CHARS) {
    return `The name must be at most ${MAX_NAME_CHARS} characters.`;
  }

  return null;
}

/**
 * The name shown beside the avatar: the first word of the name or, with no
 * name, the email address before the `@`.
 */
export function firstNameOf(user: User): string {
  const [first] = user.name.trim().split(/\s+/);
  return first || user.email.trim().split('@')[0] || '';
}

/** The letter shown in the avatar: the first of the name, or of the email. */
export function initialOf(user: User): string {
  const source = user.name.trim() || user.email.trim();
  const first = [...source][0];

  return first ? first.toUpperCase() : '?';
}
