import { StrictMode, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import FlowApp from './flow/FlowApp';
import { Room } from './room/Room';
import type { TrackLevel } from './types';
import '@fontsource-variable/inter';
import './styles.css';
import './tokens.css';

// The saved theme, also for pages that do not mount App (the room).
const theme = localStorage.getItem('speculos.theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
document.documentElement.dataset.theme = theme;
document.documentElement.classList.toggle('dark', theme === 'dark');

// The flow UI is the default; #/room/<track>/<stage> is a track's room, and
// the full classic UI stays at /?ui=classic.
const classic = new URLSearchParams(location.search).get('ui') === 'classic';

function Root() {
  const [hash, setHash] = useState(location.hash);
  useEffect(() => {
    const on = () => setHash(location.hash);
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);
  const m = hash.match(/^#\/room(?:\/(\d+))?(?:\/(intake|context|container|component|code))?/);
  if (m) return <Room track={Number(m[1] ?? 0)} stage={m[2] as TrackLevel | 'intake' | undefined} />;
  return classic ? <App /> : <FlowApp />;
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
