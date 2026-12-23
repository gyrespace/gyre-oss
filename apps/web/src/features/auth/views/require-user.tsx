import { type ParentComponent, Show, useContext } from 'solid-js';
import { SignInCard } from '../components/sign-in-card';
import { SessionContext } from '../context/session-context';
import { describeSignInFailure } from '../core/user';

/**
 * Shows its children only to a signed-in user; everyone else gets the
 * sign-in card. Wrap a page in it to make the page private.
 *
 * This decides what to render, not what is allowed: the API checks the
 * session on every request.
 */
export const RequireUser: ParentComponent = (props) => {
  const session = useContext(SessionContext);

  const problem =
    session.signInFailure === null
      ? null
      : describeSignInFailure(session.signInFailure);

  return (
    <Show
      when={session.user()}
      fallback={
        <SignInCard
          signInUrl={session.signInUrl}
          problem={problem}
          deleted={session.deletedAccount()}
        />
      }
    >
      {props.children}
    </Show>
  );
};
