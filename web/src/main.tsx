import { StrictMode, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { Room } from './room/Room';
import type { StageKey } from './room/fixture';
import '@fontsource-variable/inter';
import './styles.css';
import './tokens.css';

// The saved theme, also for pages that do not mount App (the room).
const theme = localStorage.getItem('speculos.theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
document.documentElement.dataset.theme = theme;
document.documentElement.classList.toggle('dark', theme === 'dark');

// #/room/<track>/<stage> is the room prototype; everything else is the app.
function Root() {
  const [hash, setHash] = useState(location.hash);
  useEffect(() => {
    const on = () => setHash(location.hash);
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);
  const m = hash.match(/^#\/room(?:\/[^/]+\/(context|container|component|code))?/);
  return m ? <Room stage={(m[1] as StageKey) ?? 'container'} /> : <App />;
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
