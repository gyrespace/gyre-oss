import { expect, test } from 'vitest';
import { connectionLine, importLine, type MailAccess } from './mail-access';

const now = new Date('2026-12-17T15:00:00Z');

function access(
  changes: Partial<Omit<MailAccess, 'import'>> & {
    import?: Partial<MailAccess['import']>;
  }
): MailAccess {
  return {
    connected: false,
    connectedUntil: null,
    ...changes,
    import: {
      status: 'completed',
      storedCount: 5100,
      inboxTotal: null,
      finishedAt: null,
      ...changes.import,
    },
  };
}

test('a connection says how long it has left', () => {
  const line = connectionLine(
    access({
      connected: true,
      connectedUntil: new Date('2026-12-17T15:40:00Z'),
    }),
    now
  );

  expect(line).toMatch(/^Connected until .+ \(about 40 minutes left\)$/);
  expect(
    connectionLine(
      access({
        connected: true,
        connectedUntil: new Date('2026-12-17T16:00:00Z'),
      }),
      now
    )
  ).toContain('(about an hour left)');
});

test('no connection says why when it can', () => {
  expect(connectionLine(access({}), now)).toBe('Not connected right now');
  expect(
    connectionLine(access({ import: { status: 'access_not_granted' } }), now)
  ).toBe('Not connected: Gmail access was not allowed when you signed in');
});

test('the import reads as a sentence for each state', () => {
  expect(
    importLine(access({ import: { status: 'never_run', storedCount: 0 } }))
  ).toBe('Nothing imported yet');
  expect(
    importLine(
      access({
        import: { status: 'running', storedCount: 2500, inboxTotal: 7559 },
      })
    )
  ).toBe('Importing: 2,500 emails of about 7,559');
  expect(
    importLine(access({ import: { status: 'paused', storedCount: 1 } }))
  ).toBe('Paused at 1 email: sign in again to carry on');
  expect(
    importLine(access({ import: { status: 'failed', storedCount: 900 } }))
  ).toBe('Stopped at 900 emails after an error');
  expect(
    importLine(
      access({ import: { finishedAt: new Date('2026-12-17T10:00:00Z') } })
    )
  ).toMatch(/^5,100 emails imported, finished /);
});
