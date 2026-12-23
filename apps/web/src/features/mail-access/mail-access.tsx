import type { ParentComponent } from 'solid-js';
import { MailAccessContext } from './context/mail-access-context';
import { createMailAccess } from './primitives/create-mail-access';
import { apiMailAccessSource } from './queries/api-mail-access-source';

/** The Gmail access section's data as the app mounts it: the API. */
export const MailAccessProvider: ParentComponent = (props) => (
  <MailAccessContext value={createMailAccess(apiMailAccessSource)}>
    {props.children}
  </MailAccessContext>
);
