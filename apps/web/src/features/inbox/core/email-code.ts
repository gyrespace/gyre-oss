/**
 * The short form of an email's id in the app's addresses.
 *
 * An email's id is a UUID, 36 characters with its dashes. In an address
 * it is written as its 128 bits in base 62 (digits, then upper- and
 * lower-case letters), always 22 characters:
 * `01a289be-ff7b-7542-9b65-bd4d8d7ebdb1` ↔ `035GtENn2bYtXgrrFmYfsf`. Only the
 * address changes: the API, the database and the logs keep the UUID, and
 * the page turns the code back into it before asking for the email.
 *
 * The code carries nothing but the id, which is no secret: the API serves
 * an email only to its owner, whatever address asks for it.
 */

const ALPHABET =
  '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
const BASE = BigInt(ALPHABET.length);
/** 62^22 is the first power of 62 above 2^128. */
const CODE_LENGTH = 22;
const MAX = (1n << 128n) - 1n;

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CODE = /^[0-9A-Za-z]{22}$/;

/** Whether `value` is a UUID, in either case. */
export function isUuid(value: string): boolean {
  return UUID.test(value);
}

/** The 22-character code for a UUID; throws on anything else. */
export function emailCode(uuid: string): string {
  if (!isUuid(uuid)) {
    throw new Error('not a UUID');
  }
  let value = BigInt(`0x${uuid.replaceAll('-', '')}`);
  let code = '';
  for (let i = 0; i < CODE_LENGTH; i += 1) {
    code = ALPHABET[Number(value % BASE)] + code;
    value /= BASE;
  }
  return code;
}

/**
 * The UUID a code stands for, lower case with dashes, or `null` when it
 * is not one: the wrong length, a character outside the alphabet, or a
 * number past 128 bits. Each UUID has exactly one code.
 */
export function uuidFromEmailCode(code: string | undefined): string | null {
  if (code === undefined || !CODE.test(code)) {
    return null;
  }
  let value = 0n;
  for (const char of code) {
    value = value * BASE + BigInt(ALPHABET.indexOf(char));
  }
  if (value > MAX) {
    return null;
  }
  const hex = value.toString(16).padStart(32, '0');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/** Whether `value` is an email's code; for the routes' match filters. */
export function isEmailCode(value: string): boolean {
  return uuidFromEmailCode(value) !== null;
}
