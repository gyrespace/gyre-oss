import { type Accessor, createContext } from 'solid-js';
import type { SignInFailure, User } from '../core/user';

/**
 * What the auth feature needs from the outside world.
 *
 * `queries/api-auth-source.ts` implements it against the API; tests pass an
 * in-memory fake.
 */
/** What deleting an account came to. */
export type DeletedAccount = {
  /** Whether Gyre's access in the person's Google account was withdrawn. */
  readonly googleAccessRevoked: boolean;
};

export type AuthSource = {
  /** Who is signed in, or `null` when no one is. */
  currentUser(): Promise<User | null>;
  /** End the session. */
  signOut(): Promise<void>;
  /** Show `name` for the signed-in user from now on. Resolves to the updated user. */
  rename(name: string): Promise<User>;
  /**
   * Turn a chosen file into the small square picture to upload. Rejects,
   * with a message for the person, when it cannot be used.
   */
  preparePicture(file: File): Promise<Blob>;
  /** Make `picture` the signed-in user's profile picture. */
  setPicture(picture: Blob): Promise<User>;
  /** Remove the signed-in user's profile picture. */
  removePicture(): Promise<User>;
  /** Delete the signed-in user's account and everything stored for it. */
  deleteAccount(): Promise<DeletedAccount>;
  /** Where to send the browser to sign in. A full page navigation. */
  readonly signInUrl: string;
  /** Why the sign-in attempt that led to this page load failed, if one did. */
  signInFailure(): SignInFailure | null;
};

/**
 * The browser's session, shared by everything that depends on who is signed
 * in. `user` is not ready until the first answer lands, so read it under a
 * `<Loading>` boundary.
 */
export type Session = {
  /** The signed-in user, or `null` when no one is signed in. */
  user: Accessor<User | null>;
  /** True while `signOut` runs. */
  signingOut: Accessor<boolean>;
  /** Why the last sign-out failed, until the next one starts. */
  signOutFailure: Accessor<string | null>;
  /** End the session. Never rejects; a failure sets `signOutFailure`. */
  signOut: () => Promise<void>;
  /** True while `rename` runs. */
  renaming: Accessor<boolean>;
  /**
   * Change the signed-in user's display name. Resolves to `null` when it
   * was saved, or to a message saying why not. Never rejects.
   */
  rename: (name: string) => Promise<string | null>;
  /** True while the profile picture is being changed or removed. */
  changingPicture: Accessor<boolean>;
  /**
   * Make the chosen file the profile picture. Resolves to `null` when it
   * was saved, or to a message saying why not. Never rejects.
   */
  setPicture: (file: File) => Promise<string | null>;
  /** Remove the profile picture. Resolves like `setPicture`. */
  removePicture: () => Promise<string | null>;
  /** True while `deleteAccount` runs. */
  deletingAccount: Accessor<boolean>;
  /**
   * Delete the account and everything stored for it, which signs the person
   * out. Resolves to `null` when it is gone, or to a message saying why
   * not. Never rejects.
   */
  deleteAccount: () => Promise<string | null>;
  /**
   * After the account was deleted in this page: whether Gyre's access in
   * the person's Google account was withdrawn too. `null` otherwise.
   */
  deletedAccount: Accessor<DeletedAccount | null>;
  /** Where to send the browser to sign in. */
  readonly signInUrl: string;
  /** Why the sign-in attempt that led to this page load failed, if one did. */
  readonly signInFailure: SignInFailure | null;
};

export const SessionContext = createContext<Session>();
