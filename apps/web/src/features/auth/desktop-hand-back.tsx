import { onSettled } from 'solid-js';
import { appAddress, handBackFrom } from './core/hand-back';
import { HandBackView } from './views/hand-back-view';

/**
 * `/desktop/signed-in`: where a sign-in the desktop app started ends, in the
 * system browser. Public: the browser holds no session for it.
 */
export default function DesktopHandBack() {
  const handBack = handBackFrom(window.location.hash);

  onSettled(() => {
    // The code works once; keep it out of the address bar and the history.
    if (window.location.hash) {
      window.history.replaceState(null, '', window.location.pathname);
    }
    if (handBack) window.location.assign(appAddress(handBack));
  });

  return <HandBackView handBack={handBack} />;
}
