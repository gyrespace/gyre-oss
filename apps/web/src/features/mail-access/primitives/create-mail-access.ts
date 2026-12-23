import { createMemo } from 'solid-js';
import type {
  MailAccessSource,
  MailAccessState,
} from '../context/mail-access-context';

/** Ask once, when the section is first shown. */
export function createMailAccess(source: MailAccessSource): MailAccessState {
  return { access: createMemo(() => source.get(), { lazy: true }) };
}
