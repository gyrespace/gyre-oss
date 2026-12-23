import { FOLDER_NAMES } from '@app/features/inbox/core/email';
import { isEmailCode } from '@app/features/inbox/core/email-code';
import { SETTINGS_TAB_NAMES } from '@app/features/settings/core/settings';
import { createRouter } from '@solidjs/router';
import { lazy } from 'solid-js';

// The route tree is the single source of truth for matching and for the
// typed `paths` URL builder. Add a page by adding its route here; each page
// is its own chunk.
export const Router = createRouter({
  routes: [
    { path: '/', component: lazy(() => import('@app/features/inbox/inbox')) },
    {
      // A Gmail folder; the inbox itself is the home page.
      path: '/mail/:folder',
      matchFilters: { folder: [...FOLDER_NAMES] },
      component: lazy(() => import('@app/features/inbox/inbox')),
    },
    {
      // One of the person's own Gmail labels, read only.
      path: '/label/:label',
      matchFilters: { label: /^Label_[0-9]+$/ },
      component: lazy(() => import('@app/features/inbox/inbox')),
    },
    {
      // One email, opened from a folder or a label: the address says which,
      // and names the email by its short code (core/email-code).
      path: '/mail/:folder/:email',
      matchFilters: { folder: [...FOLDER_NAMES], email: isEmailCode },
      component: lazy(() => import('@app/features/inbox/email')),
    },
    {
      path: '/label/:label/:email',
      matchFilters: { label: /^Label_[0-9]+$/, email: isEmailCode },
      component: lazy(() => import('@app/features/inbox/email')),
    },
    {
      // The former address of an email, `/emails/<uuid>?folder=…`: moved to
      // the one above.
      path: '/emails/:id',
      component: lazy(() => import('@app/features/inbox/email')),
    },
    {
      path: '/compose',
      component: lazy(() => import('@app/features/inbox/compose')),
    },
    {
      path: '/notes',
      component: lazy(() => import('@app/features/notes/notes')),
    },
    {
      // The settings page; each tab has its own address.
      path: '/settings/:tab?',
      matchFilters: { tab: [...SETTINGS_TAB_NAMES] },
      component: lazy(() => import('@app/features/settings/settings')),
    },
    {
      // Former pages, now settings tabs: they move to the tab's address.
      path: ['/profile', '/appearance'],
      component: lazy(() => import('@app/features/settings/settings')),
    },
    // Public: readable without an account, as Google's review requires.
    {
      path: '/privacy',
      component: lazy(() => import('@app/features/legal/privacy')),
    },
    {
      path: '/terms',
      component: lazy(() => import('@app/features/legal/terms')),
    },
    {
      path: '/contact',
      component: lazy(() => import('@app/features/legal/contact')),
    },
    {
      // Where a sign-in the desktop app started ends, in the system browser.
      path: '/desktop/signed-in',
      component: lazy(() => import('@app/features/auth/desktop-hand-back')),
    },
    { path: '*404', component: lazy(() => import('./not-found')) },
  ],
});

export const { paths } = Router;
