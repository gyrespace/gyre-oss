import './index.css';

import { render } from '@solidjs/web';
import { Root } from './routes/Root';

const root = document.getElementById('root');

if (!root) {
  throw new Error('Root element not found');
}

render(() => <Root />, root);
