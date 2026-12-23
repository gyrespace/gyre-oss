import type { AuthSource } from '../context/session-context';
import type { SignInFailure, User } from '../core/user';

type FakeAuthOptions = {
  /** Who is signed in when the page loads. */
  user?: User | null;
  /** The failed sign-in that led to this page load, if any. */
  signInFailure?: SignInFailure | null;
  /** Whether deleting withdraws Gyre's access at Google; by default it does. */
  googleAccessRevoked?: boolean;
};

/**
 * An in-memory `AuthSource` for tests. `failNextSignOut` makes the next
 * sign-out reject with that message, once.
 */
export function createFakeAuthSource(options: FakeAuthOptions = {}) {
  let user = options.user ?? null;
  let signOutFailure: string | null = null;
  let signOuts = 0;
  let renameFailure: string | null = null;
  let pictureFailure: string | null = null;
  let deleteFailure: string | null = null;
  let deletions = 0;
  const pictures: Blob[] = [];
  const renames: string[] = [];

  const source: AuthSource = {
    async currentUser() {
      return user;
    },

    async signOut() {
      signOuts += 1;

      if (signOutFailure !== null) {
        const message = signOutFailure;
        signOutFailure = null;
        throw new Error(message);
      }

      user = null;
    },

    async rename(name) {
      if (user === null) {
        throw new Error('Sign in to continue.');
      }

      if (renameFailure !== null) {
        const message = renameFailure;
        renameFailure = null;
        throw new Error(message);
      }

      renames.push(name);
      user = { ...user, name: name.trim() };
      return user;
    },

    // No canvas in the test DOM: the chosen file is used as it is.
    async preparePicture(file) {
      return file;
    },

    async setPicture(picture) {
      if (user === null) {
        throw new Error('Sign in to continue.');
      }

      if (pictureFailure !== null) {
        const message = pictureFailure;
        pictureFailure = null;
        throw new Error(message);
      }

      pictures.push(picture);
      user = { ...user, avatarUrl: `/fake/avatar?v=${pictures.length}` };
      return user;
    },

    async removePicture() {
      if (user === null) {
        throw new Error('Sign in to continue.');
      }

      user = { ...user, avatarUrl: null };
      return user;
    },

    async deleteAccount() {
      if (user === null) {
        throw new Error('Sign in to continue.');
      }

      if (deleteFailure !== null) {
        const message = deleteFailure;
        deleteFailure = null;
        throw new Error(message);
      }

      deletions += 1;
      user = null;
      return { googleAccessRevoked: options.googleAccessRevoked ?? true };
    },

    signInUrl: '/api/auth/google/login',

    signInFailure() {
      return options.signInFailure ?? null;
    },
  };

  return {
    source,
    failNextSignOut(message: string) {
      signOutFailure = message;
    },
    signOuts() {
      return signOuts;
    },
    failNextRename(message: string) {
      renameFailure = message;
    },
    renames() {
      return [...renames];
    },
    failNextPicture(message: string) {
      pictureFailure = message;
    },
    pictures() {
      return [...pictures];
    },
    failNextDelete(message: string) {
      deleteFailure = message;
    },
    deletions() {
      return deletions;
    },
  };
}
