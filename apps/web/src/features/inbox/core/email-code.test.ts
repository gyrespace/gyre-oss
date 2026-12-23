import { expect, test } from 'vitest';
import {
  emailCode,
  isEmailCode,
  isUuid,
  uuidFromEmailCode,
} from './email-code';

const ID = '01a289be-ff7b-7542-9b65-bd4d8d7ebdb1';
const CODE = '035GtENn2bYtXgrrFmYfsf';

test('an id is written as 22 letters and digits, and read back', () => {
  expect(emailCode(ID)).toBe(CODE);
  expect(uuidFromEmailCode(CODE)).toBe(ID);
});

test('every code is 22 characters, the smallest and largest ids too', () => {
  const smallest = '00000000-0000-0000-0000-000000000000';
  const largest = 'ffffffff-ffff-ffff-ffff-ffffffffffff';
  expect(emailCode(smallest)).toBe('0000000000000000000000');
  expect(emailCode(largest)).toBe('7n42DGM5Tflk9n8mt7Fhc7');
  expect(uuidFromEmailCode('0000000000000000000000')).toBe(smallest);
  expect(uuidFromEmailCode('7n42DGM5Tflk9n8mt7Fhc7')).toBe(largest);
});

test('an id in capitals has the same code, read back in lower case', () => {
  expect(emailCode(ID.toUpperCase())).toBe(CODE);
});

test('round trips for many ids', () => {
  for (let i = 0; i < 200; i += 1) {
    const id = crypto.randomUUID();
    const code = emailCode(id);
    expect(code).toMatch(/^[0-9A-Za-z]{22}$/);
    expect(uuidFromEmailCode(code)).toBe(id);
  }
});

test('what is not a code reads as no id', () => {
  for (const bad of [
    undefined,
    '',
    CODE.slice(1), // too short
    `${CODE}0`, // too long
    '035GtENn2bYtXgrrFmYfs-', // outside the alphabet
    '035GtENn2bYtXgrrFmYfs%',
    '7n42DGM5Tflk9n8mt7Fhc8', // past 128 bits
    'zzzzzzzzzzzzzzzzzzzzzz',
    ID,
  ]) {
    expect(uuidFromEmailCode(bad)).toBeNull();
    if (bad !== undefined) {
      expect(isEmailCode(bad)).toBe(false);
    }
  }
  expect(isEmailCode(CODE)).toBe(true);
});

test('only a UUID has a code', () => {
  expect(isUuid(ID)).toBe(true);
  expect(isUuid('email-1')).toBe(false);
  expect(() => emailCode('email-1')).toThrow();
  expect(() => emailCode(`${ID}0`)).toThrow();
});
