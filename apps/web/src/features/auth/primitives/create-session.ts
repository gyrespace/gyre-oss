import {
  action,
  createMemo,
  createOptimistic,
  createSignal,
  refresh,
} from 'solid-js';
import type {
  AuthSource,
  DeletedAccount,
  Session,
} from '../context/session-context';

/**
 * The browser's session as reactive state, with no markup.
 *
 * `user` asks the source once and again after a sign-out. Signing in is a
 * full page navigation, so a new page load is what picks up a new session.
 */
export function createSession(source: AuthSource): Session {
  const user = createMemo(() => source.currentUser());

  // True only while `signOut` runs: optimistic writes revert when it settles.
  const [signingOut, setSigningOut] = createOptimistic(false);

  const [signOutFailure, setSignOutFailure] = createSignal<string | null>(null);

  const signOut = action(async function* () {
    setSigningOut(true);
    setSignOutFailure(null);

    try {
      await source.signOut();
    } catch (error) {
      // `yield` re-enters the action's transaction after an await.
      yield;
      setSignOutFailure(
        error instanceof Error ? error.message : 'Could not sign out.'
      );
      return;
    }

    // Ask again who is signed in: now no one, which unmounts everything
    // that was rendered for the previous user.
    yield;
    refresh(user);
  });

  const [renaming, setRenaming] = createOptimistic(false);

  const rename = async (name: string): Promise<string | null> => {
    let problem: string | null = null;

    await action(async function* () {
      setRenaming(true);

      try {
        await source.rename(name);
      } catch (error) {
        problem =
          error instanceof Error ? error.message : 'Could not save the name.';
        return;
      }

      // Ask again who is signed in, so the header and every page show the
      // new name.
      yield;
      refresh(user);
    })();

    return problem;
  };

  const [changingPicture, setChangingPicture] = createOptimistic(false);

  /** Run `change` as a picture change: flag it, report any failure, then refresh the user. */
  const changePicture = async (
    change: () => Promise<unknown>
  ): Promise<string | null> => {
    let problem: string | null = null;

    await action(async function* () {
      setChangingPicture(true);

      try {
        await change();
      } catch (error) {
        problem =
          error instanceof Error
            ? error.message
            : 'Could not change the picture.';
        return;
      }

      yield;
      refresh(user);
    })();

    return problem;
  };

  const [deletingAccount, setDeletingAccount] = createOptimistic(false);
  const [deletedAccount, setDeletedAccount] =
    createSignal<DeletedAccount | null>(null);

  const deleteAccount = async (): Promise<string | null> => {
    let problem: string | null = null;

    await action(async function* () {
      setDeletingAccount(true);

      try {
        setDeletedAccount(await source.deleteAccount());
      } catch (error) {
        problem =
          error instanceof Error
            ? error.message
            : 'Could not delete the account.';
        return;
      }

      // The account is gone and so is the session: ask again who is signed
      // in, now no one, which unmounts everything shown for them.
      yield;
      refresh(user);
    })();

    return problem;
  };

  return {
    user,
    signingOut,
    signOutFailure,
    signOut,
    renaming,
    rename,
    changingPicture,
    setPicture: (file) =>
      changePicture(async () =>
        source.setPicture(await source.preparePicture(file))
      ),
    removePicture: () => changePicture(() => source.removePicture()),
    deletingAccount,
    deleteAccount,
    deletedAccount,
    signInUrl: source.signInUrl,
    signInFailure: source.signInFailure(),
  };
}
