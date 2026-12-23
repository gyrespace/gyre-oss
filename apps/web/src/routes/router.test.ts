import { expect, test } from 'vitest';
import { Router } from './router';

const CODE = '035GtENn2bYtXgrrFmYfsf';

/** The path of the route `url` lands on, or null for the not-found page. */
const routeOf = (url: string) => {
  const found = Router.match(url);
  const leaf = found?.at(-1);
  return leaf?.path ?? null;
};

test('an email opens under its folder or label, by a valid code only', () => {
  expect(routeOf(`/mail/inbox/${CODE}`)).toContain(':email');
  expect(routeOf(`/mail/spam/${CODE}`)).toContain(':email');
  expect(routeOf(`/label/Label_3/${CODE}`)).toContain(':email');
  // Not a folder, not a code, or past 128 bits: not an email.
  expect(routeOf(`/mail/nowhere/${CODE}`)).toContain('*');
  expect(routeOf('/mail/inbox/abc')).toContain('*');
  expect(routeOf('/mail/inbox/zzzzzzzzzzzzzzzzzzzzzz')).toContain('*');
});

test('the folder lists and the former email address still match', () => {
  expect(routeOf('/mail/sent')).toBe('/mail/:folder');
  expect(routeOf('/emails/01a289be-ff7b-7542-9b65-bd4d8d7ebdb1')).toBe(
    '/emails/:id'
  );
});
