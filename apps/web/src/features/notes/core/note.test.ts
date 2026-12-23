import { expect, test } from 'vitest';
import { draftProblem } from './note';

test('a draft with a title has no problem', () => {
  expect(draftProblem({ title: 'Groceries', body: '' })).toBeNull();
});

test('a draft whose title is only whitespace cannot be saved', () => {
  expect(draftProblem({ title: '  \n', body: 'milk' })).toBe(
    'Give the note a title.'
  );
});
