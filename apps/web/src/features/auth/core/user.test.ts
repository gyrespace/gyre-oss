import { expect, test } from 'vitest';
import {
  describeSignInFailure,
  firstNameOf,
  initialOf,
  signInFailureFrom,
} from './user';

test('an address without an outcome has no sign-in failure', () => {
  expect(signInFailureFrom('')).toBeNull();
  expect(signInFailureFrom('?page=2')).toBeNull();
});

test('the outcomes the API sends are recognised', () => {
  expect(signInFailureFrom('?signin=failed')).toBe('failed');
  expect(signInFailureFrom('?signin=unverified')).toBe('unverified');
});

test('an outcome the API never sends is ignored', () => {
  expect(signInFailureFrom('?signin=<script>')).toBeNull();
});

test('an unverified email gets its own explanation', () => {
  expect(describeSignInFailure('unverified')).toContain('verified');
  expect(describeSignInFailure('failed')).toBe(
    'Sign-in did not complete. Try again.'
  );
});

test('the avatar letter comes from the name, then the email', () => {
  expect(
    initialOf({
      id: '1',
      name: 'ada lovelace',
      email: 'x@y.z',
      avatarUrl: null,
    })
  ).toBe('A');
  expect(
    initialOf({ id: '1', name: '  ', email: 'grace@y.z', avatarUrl: null })
  ).toBe('G');
  expect(initialOf({ id: '1', name: '', email: '', avatarUrl: null })).toBe(
    '?'
  );
});

test('the name beside the avatar is the first name, or the email before the @', () => {
  const user = (name: string, email = 'x@y.z') => ({
    id: '1',
    name,
    email,
    avatarUrl: null,
  });
  expect(firstNameOf(user('Ada Lovelace'))).toBe('Ada');
  expect(firstNameOf(user('  Grace   Brewster Hopper '))).toBe('Grace');
  expect(firstNameOf(user('', 'mahesh@example.com'))).toBe('mahesh');
  expect(firstNameOf(user('', ''))).toBe('');
});
