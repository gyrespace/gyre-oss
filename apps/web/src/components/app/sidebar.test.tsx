import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, beforeEach, expect, test } from 'vitest';
import { clampWidth, SIDEBAR_WIDTH, Sidebar } from './sidebar';

let dispose: (() => void) | undefined;

beforeEach(() => localStorage.clear());

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function showSidebar() {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(
    () => <Sidebar inGmail account={() => <span>account</span>} />,
    container
  );
}

const toggle = () =>
  document.querySelector<HTMLButtonElement>('aside button[aria-expanded]');
const sectionNames = () =>
  [...document.querySelectorAll('nav[aria-label="Sections"] a')].map((link) => [
    link.textContent,
    link.querySelector('.sr-only') !== null,
  ]);

test('the sidebar folds to icons and back, and the choice is remembered', () => {
  showSidebar();
  expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
  expect(toggle()?.getAttribute('aria-label')).toBe('Collapse the sidebar');
  expect(sectionNames()).toEqual([
    ['Gmail', false],
    ['Notes', false],
  ]);

  toggle()?.click();
  flush();
  expect(toggle()?.getAttribute('aria-expanded')).toBe('false');
  expect(toggle()?.getAttribute('aria-label')).toBe('Expand the sidebar');
  // The names stay for screen readers, and the whole menu shows while the
  // pointer is over the strip.
  expect(sectionNames()).toEqual([
    ['Gmail', true],
    ['Notes', true],
  ]);
  expect(
    document.querySelector('nav[aria-label="Sections"] .sr-only')?.className
  ).toContain('group-hover/sidebar:not-sr-only');

  // Shown again later, it stays folded.
  dispose?.();
  document.body.replaceChildren();
  showSidebar();
  expect(toggle()?.getAttribute('aria-expanded')).toBe('false');
  expect(document.body.textContent).toContain('account');
});

const edge = () => document.querySelector<HTMLElement>('[role="separator"]');
const sidebarWidth = () => document.querySelector('aside')?.style.width;

test('dragging the edge resizes the sidebar, within limits, and is remembered', () => {
  showSidebar();
  expect(sidebarWidth()).toBe('240px');

  const handle = edge();
  if (!handle) throw new Error('no resize edge');
  const pointer = (type: string, clientX: number) =>
    handle.dispatchEvent(
      new PointerEvent(type, { clientX, button: 0, bubbles: true })
    );

  pointer('pointerdown', 240);
  pointer('pointermove', 300);
  flush();
  expect(sidebarWidth()).toBe('300px');
  // Never wider than the limit, however far the pointer goes.
  pointer('pointermove', 900);
  flush();
  expect(sidebarWidth()).toBe(`${SIDEBAR_WIDTH.max}px`);
  pointer('pointermove', 320);
  pointer('pointerup', 320);
  flush();
  expect(handle.getAttribute('aria-valuenow')).toBe('320');

  // A move after letting go does nothing.
  pointer('pointermove', 100);
  flush();
  expect(sidebarWidth()).toBe('320px');

  dispose?.();
  document.body.replaceChildren();
  showSidebar();
  expect(sidebarWidth()).toBe('320px');
});

test('the edge resizes from the keyboard, and a double click resets it', () => {
  showSidebar();
  const handle = edge();
  if (!handle) throw new Error('no resize edge');
  const press = (key: string) =>
    handle.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));

  press('ArrowRight');
  flush();
  expect(sidebarWidth()).toBe('256px');
  press('Home');
  flush();
  expect(sidebarWidth()).toBe(`${SIDEBAR_WIDTH.min}px`);
  press('ArrowLeft');
  flush();
  expect(sidebarWidth()).toBe(`${SIDEBAR_WIDTH.min}px`);

  handle.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
  flush();
  expect(sidebarWidth()).toBe('240px');
});

test('folded, there is no edge to drag, and a stored width out of range is clamped', () => {
  localStorage.setItem('gyre.sidebar-width', '5000');
  showSidebar();
  expect(sidebarWidth()).toBe(`${SIDEBAR_WIDTH.max}px`);

  toggle()?.click();
  flush();
  expect(edge()).toBeNull();

  expect(clampWidth(Number('nonsense'))).toBe(SIDEBAR_WIDTH.initial);
  expect(clampWidth(10)).toBe(SIDEBAR_WIDTH.min);
});
