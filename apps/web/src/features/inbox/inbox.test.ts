import { expect, test } from 'vitest';
import { emailHref, folderHref } from './inbox';

const ID = '01a289be-ff7b-7542-9b65-bd4d8d7ebdb1';
const CODE = '035GtENn2bYtXgrrFmYfsf';

test('an email opened from a folder is under that folder, by its code', () => {
  expect(emailHref(ID, { kind: 'folder', folder: 'inbox' })).toBe(
    `/mail/inbox/${CODE}`
  );
  expect(emailHref(ID, { kind: 'folder', folder: 'all_mail' })).toBe(
    `/mail/all_mail/${CODE}`
  );
});

test('an email opened from a label is under that label, by its code', () => {
  expect(emailHref(ID, { kind: 'label', id: 'Label_12' })).toBe(
    `/label/Label_12/${CODE}`
  );
});

test('the address carries nothing about the email but its code', () => {
  const href = emailHref(ID, { kind: 'folder', folder: 'sent' });
  expect(href).not.toContain('?');
  expect(href).not.toContain(ID);
});

test('an id that is not a UUID keeps the former address', () => {
  expect(emailHref('email-1', { kind: 'folder', folder: 'sent' })).toBe(
    '/emails/email-1?folder=sent'
  );
});

test('the inbox itself stays the home page', () => {
  expect(folderHref('inbox')).toBe('/');
  expect(folderHref('sent')).toBe('/mail/sent');
});
