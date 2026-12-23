import { type ParentComponent, Show, useContext } from 'solid-js';
import { SessionContext } from '../context/session-context';

/**
 * Shows its children only while someone is signed in, and nothing
 * otherwise. Use it for parts of the page chrome that only make sense with
 * an account, such as navigation to private pages.
 *
 * This decides what to render, not what is allowed: the API checks the
 * session on every request.
 */
export const SignedIn: ParentComponent = (props) => {
  const session = useContext(SessionContext);

  return <Show when={session.user()}>{props.children}</Show>;
};
