import { Show, useContext } from 'solid-js';
import { UserMenu } from '../components/user-menu';
import { SessionContext } from '../context/session-context';
import { firstNameOf, initialOf } from '../core/user';

type SessionMenuProps = {
  /** Where the settings page is. */
  settingsHref: string;
  /** Which way the menu opens; below the button unless said. */
  placement?: 'below' | 'above';
  /** Show the person's first name beside the avatar. */
  showFirstName?: boolean;
  /** Classes for that name. */
  firstNameClass?: string;
};

/** The header's corner: the signed-in user's account menu, or nothing. */
export function SessionMenu(props: SessionMenuProps) {
  const session = useContext(SessionContext);

  return (
    <Show when={session.user()}>
      {(user) => (
        <UserMenu
          name={user().name}
          shownName={props.showFirstName ? firstNameOf(user()) : undefined}
          shownNameClass={props.firstNameClass}
          email={user().email}
          initial={initialOf(user())}
          avatarUrl={user().avatarUrl}
          settingsHref={props.settingsHref}
          placement={props.placement ?? 'below'}
          signingOut={session.signingOut()}
          problem={session.signOutFailure()}
          onSignOut={session.signOut}
        />
      )}
    </Show>
  );
}
