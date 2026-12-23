import { expect, test } from 'vitest';
import { describeRelease, type Release, sameRelease } from './release';

const built = (version: string, commit: string | null): Release => ({
  version,
  commit,
});

test('a release shows only its version, never its commit', () => {
  expect(describeRelease(built('0.1.0', 'a1b2c3d'))).toBe('0.1.0');
  expect(describeRelease(built('0.1.0', null))).toBe('0.1.0');
});

test('when both know their commit, the commits decide', () => {
  expect(
    sameRelease(built('0.1.0', 'a1b2c3d'), built('0.1.0', 'a1b2c3d'))
  ).toBe(true);
  expect(
    sameRelease(built('0.1.0', 'a1b2c3d'), built('0.1.0', 'f0e1d2c'))
  ).toBe(false);
});

test('without both commits, only the versions can be compared', () => {
  expect(sameRelease(built('0.1.0', null), built('0.1.0', 'a1b2c3d'))).toBe(
    true
  );
  expect(sameRelease(built('0.1.0', 'a1b2c3d'), built('0.2.0', null))).toBe(
    false
  );
});
