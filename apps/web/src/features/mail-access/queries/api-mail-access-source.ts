import { toApiError } from '@app/lib/service-clients/api-service/api-error';
import { getMailboxAccess } from '@app/lib/service-clients/api-service/generated';
import type { MailAccessSource } from '../context/mail-access-context';

/** The Gmail access source the running app uses: the API. */
export const apiMailAccessSource: MailAccessSource = {
  async get() {
    const { data, error } = await getMailboxAccess();

    if (data === undefined) {
      throw toApiError(error);
    }

    return {
      connected: data.connected,
      connectedUntil: data.connected_until
        ? new Date(data.connected_until)
        : null,
      import: {
        status: data.import.status,
        storedCount: data.import.stored_count,
        inboxTotal: data.import.inbox_total ?? null,
        finishedAt: data.import.finished_at
          ? new Date(data.import.finished_at)
          : null,
      },
    };
  },
};
