import { expect, test } from 'vitest';
import { newestFirst, notesFor, RELEASE_NOTES } from './release-notes';

test('1.1.0 says the import is faster', () => {
  expect(notesFor('1.1.0')?.points).toEqual(['Improved importing speed']);
});

test('a version without notes has none', () => {
  expect(notesFor('0.0.1')).toBeNull();
});

test('releases are listed newest first, each once', () => {
  const versions = RELEASE_NOTES.map((entry) => entry.version);
  expect(new Set(versions).size).toBe(versions.length);
  expect(versions[0]).toBe('2.0.0');
});

test('releases sort by version number, the latest first', () => {
  const sorted = newestFirst(
    ['1.2.0', '1.10.0', '1.0.0', '1.2.2', '2.0.0'].map((version) => ({
      version,
      points: [],
    }))
  ).map((entry) => entry.version);
  expect(sorted).toEqual(['2.0.0', '1.10.0', '1.2.2', '1.2.0', '1.0.0']);
});
