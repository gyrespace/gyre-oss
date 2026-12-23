import type { ParentComponent } from 'solid-js';
import { AboutContext } from './context/about-context';
import { createAbout } from './primitives/create-about';
import { apiAboutSource } from './queries/api-about-source';

/** The about feature as the app mounts it: this bundle and the API. */
export const AboutProvider: ParentComponent = (props) => (
  <AboutContext value={createAbout(apiAboutSource)}>
    {props.children}
  </AboutContext>
);
