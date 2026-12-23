import { SignOutIcon } from '@app/components/app/icons';
import { type ParentComponent, Show, useContext } from 'solid-js';
import { DeleteAccount } from '../components/delete-account';
import { ProfileForm } from '../components/profile-form';
import { SessionContext } from '../context/session-context';
import { initialOf } from '../core/user';

/**
 * The signed-in person's profile card: their picture and name to change,
 * and their email to read.
 */
export function ProfileView() {
  const session = useContext(SessionContext);

  return (
    <Show when={session.user()}>
      {(user) => (
        <ProfileForm
          name={user().name}
          email={user().email}
          initial={initialOf(user())}
          avatarUrl={user().avatarUrl}
          saving={session.renaming()}
          onSave={session.rename}
          changingPicture={session.changingPicture()}
          onPicture={session.setPicture}
          onRemovePicture={session.removePicture}
        />
      )}
    </Show>
  );
}

/**
 * The Account tab of settings: the profile card, then anything the page
 * adds (Gmail access), then signing out and deleting the account, one row
 * each.
 */
export const AccountView: ParentComponent = (props) => {
  const session = useContext(SessionContext);

  return (
    <Show when={session.user()}>
      <h2 class="mb-3 text-sm font-medium">Profile</h2>
      <ProfileView />

      {props.children}

      <section
        aria-labelledby="sign-out-heading"
        class="mt-6 rounded-2xl border border-slate-200 bg-white px-5 py-4 shadow-sm dark:border-slate-800 dark:bg-slate-900"
      >
        <div class="flex items-center justify-between gap-6">
          <div>
            <h2 id="sign-out-heading" class="text-sm font-medium">
              Sign out
            </h2>
            <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              Sign out of Gyre in this browser.
            </p>
          </div>
          <button
            type="button"
            onClick={() => session.signOut()}
            disabled={session.signingOut()}
            class="flex shrink-0 items-center gap-2 rounded-full border border-slate-300 px-3 py-1.5 text-sm font-medium hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800"
          >
            <SignOutIcon />
            {session.signingOut() ? 'Signing out…' : 'Sign out'}
          </button>
        </div>
        <Show when={session.signOutFailure()}>
          <p role="alert" class="mt-2 text-sm text-red-700 dark:text-red-400">
            {session.signOutFailure()}
          </p>
        </Show>
      </section>

      <div class="mt-4">
        <DeleteAccount
          deleting={session.deletingAccount()}
          onDelete={session.deleteAccount}
        />
      </div>
    </Show>
  );
};
