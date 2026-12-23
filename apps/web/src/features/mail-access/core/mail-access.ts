/** How the import of a person's mail stands. */
export type ImportStatus =
  | 'never_run'
  | 'access_not_granted'
  | 'running'
  | 'paused'
  | 'completed'
  | 'failed';

/** Whether Gyre can reach the person's Gmail, and how their import stands. */
export type MailAccess = {
  /** Whether Gyre can read and send their mail right now. */
  readonly connected: boolean;
  /** Until when, or `null` when not connected. */
  readonly connectedUntil: Date | null;
  readonly import: {
    readonly status: ImportStatus;
    readonly storedCount: number;
    readonly inboxTotal: number | null;
    readonly finishedAt: Date | null;
  };
};

/** Where a person manages the apps that can use their Google account. */
export const GOOGLE_CONNECTIONS_URL =
  'https://myaccount.google.com/connections';

/** What Gyre may do with the Gmail permission it asks for (gmail.modify). */
export const PERMISSION =
  'Read, compose and send email, change labels, and move email to Trash. It cannot permanently delete mail.';

const count = new Intl.NumberFormat();
const time = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' });
const day = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });

/** "about 40 minutes", "about an hour", "less than a minute". */
function roughly(minutes: number): string {
  if (minutes < 1) {
    return 'less than a minute';
  }
  if (minutes >= 55) {
    return 'about an hour';
  }
  return `about ${Math.round(minutes)} ${Math.round(minutes) === 1 ? 'minute' : 'minutes'}`;
}

/** The connection, in words: whether, and until when. */
export function connectionLine(
  access: MailAccess,
  now: Date = new Date()
): string {
  if (access.connected && access.connectedUntil) {
    const left = (access.connectedUntil.getTime() - now.getTime()) / 60_000;
    return `Connected until ${time.format(access.connectedUntil)} (${roughly(left)} left)`;
  }

  if (access.import.status === 'access_not_granted') {
    return 'Not connected: Gmail access was not allowed when you signed in';
  }

  return 'Not connected right now';
}

/** The import, in words. */
export function importLine(access: MailAccess): string {
  const { status, storedCount, inboxTotal, finishedAt } = access.import;
  const emails = `${count.format(storedCount)} ${storedCount === 1 ? 'email' : 'emails'}`;

  switch (status) {
    case 'never_run':
      return 'Nothing imported yet';
    case 'access_not_granted':
      return 'Nothing imported: Gmail access was not allowed';
    case 'running':
      return inboxTotal
        ? `Importing: ${emails} of about ${count.format(inboxTotal)}`
        : `Importing: ${emails} so far`;
    case 'paused':
      return `Paused at ${emails}: sign in again to carry on`;
    case 'completed':
      return finishedAt
        ? `${emails} imported, finished ${day.format(finishedAt)}`
        : `${emails} imported`;
    case 'failed':
      return `Stopped at ${emails} after an error`;
  }
}
