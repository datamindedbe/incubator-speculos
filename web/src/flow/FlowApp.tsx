// The flow UI: Home with feature cards, a feature that opens in place into its
// session, and the Specs and Rules pages. Live through the server's WebSocket.
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, connect, type ServerMessage } from '../api';
import { voice as moderatorVoice } from '../tts';
import { LEVELS, type AgentInfo, type Decision, type Feature, type Level, type Model, type Segment, type Settings, type Suggestion, type Track } from '../types';
import { Icon } from './faces';
import { Home } from './home';
import { MonitorPage } from './more';
import { RulesPage, SpecsPage } from './pages';
import './flow.css';

export interface Live {
  connected: boolean;
  settings: Settings | null;
  features: Feature[];
  decisions: Decision[];
  /** Decisions waiting for a yes or no (pending suggestions that carry a decision). */
  suggestions: Suggestion[];
  /** Tracks of features, with their artifacts. */
  tracks: Track[];
  /** The people in speculos/people; `cat` when they may send their cat. */
  people: { id: string; name: string; role: string; cat: boolean }[];
  transcript: Segment[];
  agents: AgentInfo[];
  model: Model | null;
  modelVersion: number;
  sharedView: string | null;
  thinking: boolean;
  /** Features whose moderator is answering now: each feature has its own room. */
  thinkingIn: number[];
}

export type Sub = 'session' | 'details' | 'monitor';
type Route = { page: 'home'; open: number | null; sub: Sub; at?: Level } | { page: 'specs'; sel?: string } | { page: 'rules'; sel?: string } | { page: 'monitor' };

function parseRoute(): Route {
  const h = decodeURIComponent(location.hash.replace(/^#\/?/, ''));
  const [a, b, c, d] = h.split('/');
  if (a === 'monitor') return { page: 'monitor' };
  if (a === 'specs') return { page: 'specs', sel: b };
  if (a === 'rules') return { page: 'rules', sel: b };
  if (a === 'f' && b && /^\d+$/.test(b)) return { page: 'home', open: Number(b), sub: c === 'details' || c === 'monitor' ? c : 'session', at: c === 'at' && (LEVELS as string[]).includes(d) ? (d as Level) : undefined };
  return { page: 'home', open: null, sub: 'session' };
}

export const go = (path: string) => {
  location.hash = `/${path}`;
};

export default function FlowApp() {
  const [route, setRoute] = useState<Route>(parseRoute);
  useEffect(() => {
    const on = () => setRoute(parseRoute());
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);

  const [theme, setTheme] = useState(() => localStorage.getItem('speculos.theme') ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'));
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.classList.toggle('dark', theme === 'dark');
    localStorage.setItem('speculos.theme', theme);
  }, [theme]);

  const [live, setLive] = useState<Live>({
    connected: false,
    settings: null,
    features: [],
    decisions: [],
    suggestions: [],
    tracks: [],
    people: [],
    transcript: [],
    agents: [],
    model: null,
    modelVersion: 0,
    sharedView: null,
    thinking: false,
    thinkingIn: [],
  });
  const patch = useCallback((p: Partial<Live> | ((l: Live) => Partial<Live>)) => setLive((l) => ({ ...l, ...(typeof p === 'function' ? p(l) : p) })), []);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef(0);
  const flash = useCallback((m: string) => {
    setToast(m);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 4000);
  }, []);
  useEffect(() => {
    const on = (e: Event) => flash((e as CustomEvent<string>).detail);
    window.addEventListener('speculos:error', on);
    return () => window.removeEventListener('speculos:error', on);
  }, [flash]);

  const loadAgents = useCallback(() => void api.agents().then((agents) => patch({ agents })).catch(() => undefined), [patch]);
  useEffect(loadAgents, [loadAgents]);
  useEffect(() => void fetch('/api/people').then((r) => r.json()).then((people) => patch({ people })).catch(() => undefined), [patch]);

  useEffect(() => {
    const onMessage = (m: ServerMessage) => {
      switch (m.type) {
        case 'hello':
          patch({
            settings: m.settings,
            transcript: m.transcript,
            decisions: m.decisions ?? [],
            suggestions: m.suggestions ?? [],
            tracks: m.tracks?.tracks ?? [],
            features: m.features ?? [],
            model: m.state.model,
            modelVersion: m.state.version,
            sharedView: m.sharedView ?? null,
          });
          break;
        case 'model':
          patch({ model: m.model, modelVersion: m.version });
          break;
        case 'features':
          patch({ features: m.features });
          break;
        case 'tracks':
          patch({ tracks: m.tracks });
          break;
        case 'decisions':
          patch({ decisions: m.decisions });
          break;
        case 'suggestions':
          patch({ suggestions: m.suggestions });
          break;
        case 'segment':
          patch((l) => ({ transcript: [...l.transcript.slice(-299), m.segment] }));
          break;
        case 'transcript':
          patch({ transcript: m.transcript });
          break;
        case 'settings':
          patch({ settings: m.settings });
          break;
        case 'agents':
          loadAgents();
          break;
        case 'agentRuns':
          patch((l) => ({ agents: l.agents.map((a) => (m.runs[a.agent.id] ? { ...a, run: m.runs[a.agent.id] } : a)) }));
          break;
        case 'thinking':
          if (m.feature == null) patch({ thinking: m.on });
          else setLive((l) => ({ ...l, thinkingIn: m.on ? [...l.thinkingIn.filter((x) => x !== m.feature), m.feature!] : l.thinkingIn.filter((x) => x !== m.feature) }));
          break;
        case 'navigate':
          patch({ sharedView: m.view });
          break;
        case 'error':
          flash(m.message);
          break;
        case 'tts':
          moderatorVoice.chunk(m);
          break;
        case 'tts.end':
          moderatorVoice.end(m.id);
          break;
      }
    };
    const hub = connect(onMessage, (connected) => patch({ connected }));
    moderatorVoice.onInterrupt = (id) => hub.send({ type: 'tts.interrupted', id });
    return () => hub.close();
  }, [patch, flash, loadAgents]);

  const nav: [string, string, boolean][] = [
    ['', 'Home', route.page === 'home'],
    ['specs', 'Specs', route.page === 'specs'],
    ['rules', 'Rules', route.page === 'rules'],
    ['monitor', 'Monitoring', route.page === 'monitor'],
    ['room', 'Room', false],
  ];

  return (
    <div className="fw">
      <header className="fw-head">
        <h1 className="fw-brand" onClick={() => go('')}>
          {/* Four speculoos for the four C4 levels. */}
          <img src="/favicon.svg" alt="" width={22} height={22} />
          SpeculOS
        </h1>
        <nav>
          {nav.map(([p, l, cur]) => (
            <button key={l} className={cur ? 'cur' : ''} onClick={() => go(p)}>
              {l}
            </button>
          ))}
        </nav>
        <span className="fw-sp" />
        {!live.connected && <span className="fw-tag fw-warn">offline · reconnecting</span>}
        <a className="fw-quiet" href="/?ui=classic" title="The previous, full interface">
          Classic
        </a>
        <button className="fw-iconbtn" title="Light or dark" aria-label="Toggle light or dark" onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}>
          <Icon name="moon" />
        </button>
      </header>
      <div className="fw-app">
        {route.page === 'home' && <Home live={live} open={route.open} sub={route.sub} at={route.at} />}
        {route.page === 'monitor' && <MonitorPage live={live} />}
        {route.page === 'specs' && <SpecsPage live={live} sel={route.sel} />}
        {route.page === 'rules' && <RulesPage live={live} sel={route.sel} />}
      </div>
      {toast && <div className="fw-toast" role="status">{toast}</div>}
    </div>
  );
}
