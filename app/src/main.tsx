import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/500.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/ibm-plex-mono/400.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { createDemoApi } from './data/demoApi';
import { DesktopApp } from './desktop/DesktopApp';
import './styles/tokens.css';
import './styles/base.css';
import './styles/app.css';
import './styles/screens.css';

const host = document.getElementById('root');
if (host === null) {
  throw new Error('missing root element');
}

// Demo data is injected here and nowhere else. Swap this one line for a
// WorkspaceApi backed by the typed transport to run against a real workspace.
const api = createDemoApi();

createRoot(host).render(
  <StrictMode>
    <DesktopApp api={api} />
  </StrictMode>,
);
