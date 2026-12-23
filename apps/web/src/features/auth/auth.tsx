import type { ParentComponent } from 'solid-js';
import { SessionContext } from './context/session-context';
import { createSession } from './primitives/create-session';
import { apiAuthSource } from './queries/api-auth-source';

/**
 * The auth feature as the app mounts it: one session for the whole page,
 * wired to the real API. This is the only module in the feature that knows
 * about production dependencies; everything under it reads `SessionContext`.
 */
export const SessionProvider: ParentComponent = (props) => {
  const session = createSession(apiAuthSource);

  return <SessionContext value={session}>{props.children}</SessionContext>;
};
