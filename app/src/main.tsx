import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/500.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/ibm-plex-mono/400.css';
import { isTauri } from '@tauri-apps/api/core';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { createDemoApi } from './data/demoApi';
import { createTransportApi } from './data/transportApi';
import { DesktopApp } from './desktop/DesktopApp';
import { createTauriTransport } from './transport/client';
import './styles/tokens.css';
import './styles/base.css';
import './styles/app.css';
import './styles/screens.css';

const host = document.getElementById('root');
if (host === null) {
  throw new Error('missing root element');
}

// The installed shell drives the shared workspace; the browser build keeps the
// demo data so `npm run dev` still renders without a native host.
const api = isTauri()
  ? createTransportApi(createTauriTransport())
  : createDemoApi();

createRoot(host).render(
  <StrictMode>
    <DesktopApp api={api} />
  </StrictMode>,
);
