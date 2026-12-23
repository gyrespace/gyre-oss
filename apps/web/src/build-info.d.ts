// Values Vite writes into the bundle when it builds it (`define` in
// vite.config.ts). Read them only through `features/about`.

/** The web app's version, from its `package.json`. */
declare const __APP_VERSION__: string;

/** The short commit hash the bundle was built from, or `null`. */
declare const __APP_COMMIT__: string | null;
