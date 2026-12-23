import type { MailAccessSource } from '../context/mail-access-context';
import type { MailAccess } from '../core/mail-access';

/** A source that answers `access`, or fails with it when it is an `Error`. */
export function createFakeMailAccessSource(
  access: MailAccess | Error
): MailAccessSource {
  return {
    async get() {
      if (access instanceof Error) {
        throw access;
      }
      return access;
    },
  };
}
