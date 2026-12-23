import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vitest/config';
import pkg from './package.json' with { type: 'json' };

// Where `vite dev` forwards the API's paths: /api, and /oauth/callback, where
// Google sends the browser back after sign-in. In the Docker stack nginx
// does the same job, so the browser only ever talks to its own origin.
const apiProxyTarget = process.env.API_PROXY_TARGET ?? 'http://localhost:8080';

/**
 * The commit this bundle is built from, shortened, when the build is told
 * it (`GIT_SHA`, a Docker build argument) and it looks like a commit hash;
 * otherwise `null`. Settings' About section shows it.
 */
function builtFrom(raw: string | undefined): string | null {
  const value = raw?.trim() ?? '';
  return /^[0-9a-fA-F]{7,64}$/.test(value)
    ? value.slice(0, 7).toLowerCase()
    : null;
}

export default defineConfig({
  plugins: [solid(), tailwindcss()],
  // The web app's release, fixed when it is built.
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
    __APP_COMMIT__: JSON.stringify(builtFrom(process.env.GIT_SHA)),
  },
  resolve: {
    alias: {
      '@app': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    proxy: {
      '/api': apiProxyTarget,
      '/oauth/callback': apiProxyTarget,
    },
  },
  test: {
    environment: 'happy-dom',
  },
});
