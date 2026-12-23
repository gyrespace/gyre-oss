import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import { NotesContext, type NotesSource } from '../context/notes-context';
import type { Note } from '../core/note';
import { createFakeNotesSource } from '../tests/fake-notes-source';
import { NotesView } from './notes-view';

const groceries: Note = {
  id: 'note-1',
  title: 'Groceries',
  body: 'milk',
  createdAt: new Date(0),
};

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function mount(source: NotesSource) {
  const container = document.createElement('div');
  document.body.append(container);

  dispose = render(
    () => (
      <NotesContext value={source}>
        <NotesView />
      </NotesContext>
    ),
    container
  );
}

function titles() {
  return [...document.querySelectorAll('li h2')].map(
    (heading) => heading.textContent
  );
}

function titleInput() {
  const input = document.querySelector<HTMLInputElement>('input[name="title"]');

  if (!input) {
    throw new Error('title input not found');
  }

  return input;
}

function submitNote(title: string) {
  const input = titleInput();
  input.value = title;
  input.dispatchEvent(new InputEvent('input', { bubbles: true }));

  // A signal write is visible to reads only after a flush. In a browser the
  // keystroke and the submit are separate tasks; here they are one.
  flush();
  input.form?.requestSubmit();
}

test('shows the notes the source returns', async () => {
  mount(createFakeNotesSource([groceries]).source);

  expect(document.body.textContent).toContain('Loading notes…');
  await vi.waitFor(() => expect(titles()).toEqual(['Groceries']));
});

test('an empty list says so', async () => {
  mount(createFakeNotesSource().source);

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('No notes yet.')
  );
});

test('adding a note lists it first and clears the form', async () => {
  mount(createFakeNotesSource([groceries]).source);
  await vi.waitFor(() => expect(titles()).toEqual(['Groceries']));

  submitNote('Chores');

  await vi.waitFor(() => expect(titles()).toEqual(['Chores', 'Groceries']));
  expect(titleInput().value).toBe('');
});

test('a blank title is rejected without calling the source', async () => {
  const fake = createFakeNotesSource();
  const create = vi.spyOn(fake.source, 'create');
  mount(fake.source);
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('No notes yet.')
  );

  submitNote('   ');

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Give the note a title.')
  );
  expect(create).not.toHaveBeenCalled();
});

test('a failed save shows the reason and keeps the typed text', async () => {
  const fake = createFakeNotesSource();
  mount(fake.source);
  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('No notes yet.')
  );

  fake.failNext('title must be at most 200 characters');
  submitNote('Chores');

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'title must be at most 200 characters'
    )
  );
  expect(titleInput().value).toBe('Chores');
  expect(titles()).toEqual([]);
});

test('deleting a note removes it from the list', async () => {
  mount(createFakeNotesSource([groceries]).source);
  await vi.waitFor(() => expect(titles()).toEqual(['Groceries']));

  document
    .querySelector<HTMLButtonElement>('li button')
    ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('No notes yet.')
  );
});

test('a failed delete shows the reason and keeps the note', async () => {
  const fake = createFakeNotesSource([groceries]);
  mount(fake.source);
  await vi.waitFor(() => expect(titles()).toEqual(['Groceries']));

  fake.failNext('note not found');
  document
    .querySelector<HTMLButtonElement>('li button')
    ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('note not found')
  );
  expect(titles()).toEqual(['Groceries']);
});
