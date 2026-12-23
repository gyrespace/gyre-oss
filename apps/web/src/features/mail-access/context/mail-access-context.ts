import { type Accessor, createContext } from 'solid-js';
import type { MailAccess } from '../core/mail-access';

/**
 * What the Gmail access section needs from the outside world.
 *
 * `queries/api-mail-access-source.ts` implements it against the API; tests
 * pass a fake.
 */
export type MailAccessSource = {
  /** Whether Gyre can reach the person's Gmail, and how the import stands. */
  get(): Promise<MailAccess>;
};

/**
 * The Gmail connection as the section shows it. `access` is not ready until
 * the API answers, so read it under a `<Loading>` boundary.
 */
export type MailAccessState = {
  access: Accessor<MailAccess>;
};

export const MailAccessContext = createContext<MailAccessState>();
