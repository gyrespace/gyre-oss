import { describe, expect, test } from 'vitest';
import { appAddress, handBackFrom } from './hand-back';

const CODE = 'Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0_-Ab0';

describe('handBackFrom', () => {
  test('reads a code the API wrote', () => {
    expect(handBackFrom(`#code=${CODE}`)).toEqual({ kind: 'code', code: CODE });
  });

  test('reads why a sign-in failed', () => {
    expect(handBackFrom('#error=failed')).toEqual({
      kind: 'error',
      reason: 'failed',
    });
    expect(handBackFrom('#error=unverified')).toEqual({
      kind: 'error',
      reason: 'unverified',
    });
  });

  test('refuses anything the API would not write', () => {
    expect(handBackFrom('')).toBeNull();
    expect(handBackFrom('#code=short')).toBeNull();
    expect(handBackFrom(`#code=${CODE}%26error%3Dfailed`)).toBeNull();
    expect(handBackFrom('#code=<script>alert(1)</script>')).toBeNull();
    expect(handBackFrom('#error=javascript:alert(1)')).toBeNull();
    // A bad code is not rescued by an error beside it.
    expect(handBackFrom('#code=bad&error=failed')).toBeNull();
  });
});

describe('appAddress', () => {
  test('hands the code or the reason to the app', () => {
    expect(appAddress({ kind: 'code', code: CODE })).toBe(
      `gyre://signed-in?code=${CODE}`
    );
    expect(appAddress({ kind: 'error', reason: 'unverified' })).toBe(
      'gyre://signed-in?error=unverified'
    );
  });
});
