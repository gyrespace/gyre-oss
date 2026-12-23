import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, beforeEach, expect, test } from 'vitest';
import { FolderMenu } from './folder-menu';

let dispose: (() => void) | undefined;

beforeEach(() => localStorage.clear());

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function showMenu() {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => (
      <FolderMenu
        folders={[]}
        folderHref={(folder) => `/mail/${folder}`}
        labels={[{ id: 'Label_1', name: 'newsletters', unread: 23 }]}
        labelHref={(id) => `/mail/label/${id}`}
      />
    ),
    container
  );
}

const toggle = () =>
  document.querySelector<HTMLButtonElement>('button[aria-controls]');
const labelList = () => document.getElementById('folder-menu-labels');

test('the labels fold away and come back, and the choice is remembered', () => {
  showMenu();
  expect(toggle()?.textContent).toContain('Labels');
  expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
  expect(labelList()?.hidden).toBe(false);

  toggle()?.click();
  flush();
  expect(toggle()?.getAttribute('aria-expanded')).toBe('false');
  expect(labelList()?.hidden).toBe(true);

  // Shown again later, the menu keeps them folded.
  dispose?.();
  document.body.replaceChildren();
  showMenu();
  expect(labelList()?.hidden).toBe(true);

  toggle()?.click();
  flush();
  expect(labelList()?.hidden).toBe(false);
  expect(
    document.querySelector('a[href="/mail/label/Label_1"]')
  ).not.toBeNull();
});
