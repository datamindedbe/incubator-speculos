import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Tabs } from 'radix-ui';
import { DecisionsPanel } from './decisions';
import { CodeSpecs, FeatureBar } from './feature';
import type { AgentInfo, Feature, Session } from './types';
import { api, connect, report, type Diff, type ServerMessage } from './api';
import { Sequence } from './Sequence';
import { Canvas, type CanvasHandle } from './Canvas';
import { Icon } from './icons';
import { layoutView, type Layout } from './layout';
import { LanguagePanel } from './language';
import { ChatPanel } from './chat';
import { Search } from './search';
import { Elevator } from './elevator';
import { Building, FloorPanel, IdeaBoard, RideOverlay, RoomBar, RoomTable, levelOfView } from './floors';
import { countDiff, HistoryPanel, NodeDiff } from './history';
import { ModeratorVoice } from './speaker';
import { voice as moderatorVoice } from './tts';
import { Inspector, inGroup, Issues, Outline, Section, VoicePanel, type OutlineGroup } from './panels';
import { ReadOnlyArea } from './ui';
import { LEVEL, EXTERNAL, STATUS, SUBDOMAIN_LABEL, TERM_COLORS, TERM_LABEL, makePaint, type ColorBy } from './theme';
import type { Decision, Element, Issue, Lens, Model, Segment, Settings, Suggestion, Term, View } from './types';

function viewFromHash(): string {
  const h = decodeURIComponent(location.hash.replace(/^#\/?/, ''));
  return h || 'landscape';
}

function domainViews(model: Model): { view: string; title: string; depth: number }[] {
  const contexts = model.contexts ?? [];
  if (!contexts.length) return [];
  return [{ view: 'contextmap', title: 'Context map', depth: 0 }, ...contexts.map((c) => ({ view: `domain:${c.id}`, title: c.name, depth: 1 }))];
}

function availableViews(model: Model): { view: string; title: string; depth: number }[] {
  const out = [{ view: 'landscape', title: 'System landscape', depth: 0 }];
  const hasKids = (id: string) => model.elements.some((e) => e.parent === id);
  for (const s of model.elements.filter((e) => e.kind === 'system' && !e.external)) {
    out.push({ view: `context:${s.id}`, title: `${s.name} context`, depth: 1 });
    if (hasKids(s.id)) out.push({ view: `containers:${s.id}`, title: `${s.name} containers`, depth: 1 });
    for (const c of model.elements.filter((e) => e.parent === s.id && hasKids(e.id))) {
      out.push({ view: `components:${c.id}`, title: `${c.name}`, depth: 2 });
    }
  }
  return out;
}

type Tab = 'inspect' | 'language' | 'voice' | 'decisions' | 'issues' | 'history' | 'chat' | 'floor';
/** Views that are not diagrams: the server has nothing to lay out for them. */
const PAGES = ['building', 'idea'];

/** The moderator's reason when it just decided nobody answers. */
let lastModeration = 0;
function moderatorSilence(runs: Record<string, { status: string; log: string[]; at: number }>): string | null {
  const r = runs['moderator'];
  if (!r || r.status !== 'done' || r.at <= lastModeration) return null;
  lastModeration = r.at;
  const last = r.log[r.log.length - 1] ?? '';
  return last.startsWith('nobody: ') ? last.slice(8) : null;
}

export default function App() {
  const [liveModel, setModel] = useState<Model | null>(null);
  const [liveLint, setLint] = useState<Issue[]>([]);
  // A git revision being viewed (read-only), its model and its diff to the parent.
  const [rev, setRev] = useState<string | null>(null);
  const [revState, setRevState] = useState<{ model: Model; lint: Issue[]; diff: Diff } | null>(null);
  const [remote, setRemote] = useState<string | null>(null);
  const [agentUrl, setAgentUrl] = useState<string | null>(null);
  // Bumped when the server commits, so the History tab refetches.
  const [gitTick, setGitTick] = useState(0);
  const model = rev ? (revState?.model ?? null) : liveModel;
  const lint = rev ? (revState?.lint ?? []) : liveLint;
  const [version, setVersion] = useState(0);
  const [undoable, setUndoable] = useState({ undo: false, redo: false });
  const [settings, setSettings] = useState<Settings | null>(null);
  const [transcript, setTranscript] = useState<Segment[]>([]);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [connected, setConnected] = useState(false);
  const [file, setFile] = useState('');
  const [toast, setToast] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  // Diff against the last commit; `pending` is how much differs (null: no git).
  const [pendingDiff, setPendingDiff] = useState<Diff | null>(null);
  const pending = pendingDiff ? countDiff(pendingDiff) : null;
  // Selections open the inspector, except from the chat: it stays in view.
  const toInspect = () => setTab((t) => (t === 'chat' ? t : 'inspect'));
  const [widths, setWidths] = useState<{ left: number; right: number }>(() => {
    const saved = JSON.parse(localStorage.getItem('speculos.widths') ?? 'null');
    return saved ?? DEFAULT_WIDTH;
  });
  useEffect(() => localStorage.setItem('speculos.widths', JSON.stringify(widths)), [widths]);
  const [focus, setFocus] = useState<{ id: string; view: string; n: number } | null>(null);

  const [viewKey, setViewKey] = useState(viewFromHash);
  // Proposed elements show dashed and changes glow, so every view shows all of them.
  const lens: Lens = 'all';
  const [theme, setTheme] = useState(() => localStorage.getItem('speculos.theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'));
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.classList.toggle('dark', theme === 'dark'); // CopilotKit's dark styles
    localStorage.setItem('speculos.theme', theme);
  }, [theme]);
  const [group, setGroup] = useState(() => localStorage.getItem('speculos.group') === 'context');
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const [viewError, setViewError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>('voice');
  const [decisions, setDecisions] = useState<Decision[]>([]);
  const [features, setFeatures] = useState<Feature[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [agents, setAgents] = useState<AgentInfo[]>([]);
  const [thinking, setThinking] = useState(false);
  // Set once the server said hello: until then this screen's view is not the room's.
  const [synced, setSynced] = useState(false);
  // Why the moderator let nobody answer, shown for a moment.
  const [unanswered, setUnanswered] = useState<string | null>(null);
  const unansweredTimer = useRef(0);
  const [reviewing, setReviewing] = useState<number | null>(null);
  // The feature the room works on, the floor it is on, and how it works there.
  const current = [...features].reverse().find((f) => f.status === 'open') ?? null;
  const roomLevel = levelOfView(viewKey);
  const [mode, setMode] = useState<'explore' | 'converge'>('explore');
  const [ride, setRide] = useState<{ to: import('./types').Level; title: string } | null>(null);
  const lastLevel = useRef(roomLevel);
  useEffect(() => {
    // Riding to another floor closes the doors for a moment.
    if (roomLevel && lastLevel.current && roomLevel !== lastLevel.current && current) setRide({ to: roomLevel, title: current.title });
    if (roomLevel) lastLevel.current = roomLevel;
    if (roomLevel) setMode('explore');
  }, [roomLevel]); // eslint-disable-line react-hooks/exhaustive-deps
  // The code level shows its component selected.
  useEffect(() => {
    if (viewKey.startsWith('code:')) setSelected(viewKey.slice(5));
  }, [viewKey]);
  const loadAgents = useCallback(() => void api.agents().then(setAgents).catch(() => undefined), []);
  useEffect(loadAgents, [loadAgents]);
  const [flowId, setFlowId] = useState<string>('');
  const [flowStep, setFlowStep] = useState(0);

  const canvas = useRef<CanvasHandle>(null);
  const hub = useRef<ReturnType<typeof connect> | null>(null);
  const viewRef = useRef(view);
  viewRef.current = view;

  const flash = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout((flash as unknown as { t?: number }).t);
    (flash as unknown as { t?: number }).t = window.setTimeout(() => setToast(null), 3500);
  }, []);
  useEffect(() => {
    const on = (e: Event) => flash((e as CustomEvent<string>).detail);
    window.addEventListener('speculos:error', on);
    return () => window.removeEventListener('speculos:error', on);
  }, [flash]);

  const navigate = useCallback((v: string) => {
    if (v === '..') v = viewRef.current?.parentView ?? 'landscape';
    location.hash = `/${v}`;
  }, []);

  useEffect(() => {
    const onHash = () => setViewKey(viewFromHash());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  // Live connection.
  useEffect(() => {
    const onMessage = (m: ServerMessage) => {
      switch (m.type) {
        case 'hello':
          // Follow the room first; only then report what this screen shows.
          if (m.sharedView && viewFromHash() !== 'building') navigate(m.sharedView);
          setSynced(true);
          setFile(m.file);
          setModel(m.state.model);
          setVersion(m.state.version);
          setLint(m.state.lint);
          setUndoable({ undo: m.state.canUndo, redo: m.state.canRedo });
          setSettings(m.settings);
          setSuggestions(m.suggestions);
          setTranscript(m.transcript);
          setDecisions(m.decisions ?? []);
          setFeatures(m.features ?? []);
          setSessions(m.sessions ?? []);
          setReviewing(m.reviewing ?? null);
          break;
        case 'features':
          setFeatures(m.features);
          break;
        case 'sessions':
          setSessions(m.sessions);
          break;
        case 'agents':
          loadAgents();
          break;
        case 'agentRuns': {
          const note = moderatorSilence(m.runs);
          if (note) {
            setUnanswered(note);
            window.clearTimeout(unansweredTimer.current);
            unansweredTimer.current = window.setTimeout(() => setUnanswered(null), 9000);
          }
          setAgents((as) => as.map((a) => (m.runs[a.agent.id] ? { ...a, run: m.runs[a.agent.id] } : a)));
          break;
        }
        case 'thinking':
          setThinking(m.on);
          break;
        case 'reviewing':
          setReviewing(m.reviewing);
          break;
        case 'decisions':
          setDecisions(m.decisions);
          break;
        case 'model':
          setModel(m.model);
          setVersion(m.version);
          setLint(m.lint);
          setUndoable({ undo: m.canUndo, redo: m.canRedo });
          if (m.source !== 'web' && m.changes.length) flash(`${m.source}: ${m.changes.slice(0, 2).join(' · ')}${m.changes.length > 2 ? ` (+${m.changes.length - 2})` : ''}`);
          break;
        case 'segment':
          setTranscript((t) => [...t.slice(-299), m.segment]);
          break;
        case 'transcript':
          setTranscript(m.transcript);
          break;
        case 'suggestions':
          setSuggestions(m.suggestions);
          break;
        case 'navigate':
          navigate(m.view);
          if (m.speaker) flash(`${m.speaker} navigated`);
          break;
        case 'settings':
          setSettings(m.settings);
          break;
        case 'git':
          setGitTick((t) => t + 1);
          flash(m.message);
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
    hub.current = connect(onMessage, setConnected);
    moderatorVoice.onInterrupt = (id) => hub.current?.send({ type: 'tts.interrupted', id });
    return () => hub.current?.close();
  }, [flash, navigate, loadAgents]);

  useEffect(() => {
    api
      .info()
      .then((i) => {
        setRemote(i.remote ?? null);
        setAgentUrl(i.agent ?? null);
        // With an agent, the chat is where the page opens.
        if (i.agent) setTab((t) => (t === 'inspect' ? 'chat' : t));
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!rev) return setRevState(null);
    let cancelled = false;
    Promise.all([api.gitModel(rev), api.gitDiff({ rev })])
      .then(([m, diff]) => !cancelled && setRevState({ ...m, diff }))
      .catch((e) => !cancelled && (flash(String(e.message ?? e)), setRev(null)));
    return () => {
      cancelled = true;
    };
  }, [rev, flash]);

  useEffect(() => {
    if (synced && connected && viewKey !== 'building') hub.current?.send({ type: 'view', view: viewKey });
  }, [viewKey, connected, synced]);

  // The diagram always shows what changed: in a commit, or since the last
  // commit including pending suggestions.
  // Without git there is no commit to compare with.
  const diffBase = rev ? `${rev}^` : pending !== null ? 'HEAD' : undefined;
  const pendingOps = suggestions.filter((s) => s.status === 'pending').map((s) => s.id).join(',');
  // Compute and lay out the view whenever the model, view or lens changes.
  useEffect(() => {
    if (!model) return;
    if (PAGES.includes(viewKey)) {
      setView(null);
      setLayout(null);
      setViewError(null);
      return;
    }
    let cancelled = false;
    api
      .view(viewKey, lens, flowId || undefined, group ? 'context' : undefined, rev ?? undefined, diffBase)
      .then(async (v) => {
        // Text is measured for layout: wait for the web font first.
        await document.fonts.ready;
        const l = await layoutView(v);
        if (cancelled) return;
        setView(v);
        setLayout(l);
        setViewError(null);
      })
      .catch((e) => !cancelled && setViewError(String(e.message ?? e)));
    return () => {
      cancelled = true;
    };
  }, [model, version, viewKey, lens, flowId, group, rev, diffBase, pendingOps]);

  useEffect(() => {
    api
      .gitDiff({ from: 'HEAD' })
      .then(setPendingDiff)
      .catch(() => setPendingDiff(null));
  }, [version, gitTick]);

  useEffect(() => localStorage.setItem('speculos.group', group ? 'context' : ''), [group]);

  // Keyboard shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        return setSearching((s) => !s);
      }
      // Radix drop-downs and dialogs use letters and Escape themselves, tabs the arrows.
      const at = e.target as HTMLElement;
      if (at.closest('input, textarea, select, [role=combobox], [role=listbox], [role=alertdialog]')) return;
      if (e.key.startsWith('Arrow') && at.closest('[role=tablist]')) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
        if (rev) return;
        e.preventDefault();
        (e.shiftKey ? api.redo() : api.undo()).catch(() => {});
      } else if (e.key === '/') {
        e.preventDefault();
        setSearching(true);
      } else if (e.key === 'Escape') setSelected(null);
      else if (e.key === 'f') canvas.current?.fit();
      else if (e.key === 'Backspace' && view?.parentView) navigate(view.parentView);
      else if (flowId && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        const n = model?.flows.find((f) => f.id === flowId)?.steps.length ?? 0;
        setFlowStep((s) => Math.max(0, Math.min(n, s + (e.key === 'ArrowRight' ? 1 : -1))));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [view, flowId, model, navigate, rev]);

  const views = useMemo(() => (model ? availableViews(model) : []), [model]);
  const dviews = useMemo(() => (model ? domainViews(model) : []), [model]);
  const hasContexts = (model?.contexts ?? []).length > 0;
  // Colour shows the bounded context; the level when there are none.
  const effectiveColorBy: ColorBy = hasContexts ? 'context' : 'level';
  const paint = useMemo(() => makePaint(model, effectiveColorBy), [model, effectiveColorBy]);
  const domainView = viewKey === 'contextmap' || viewKey.startsWith('domain:');
  const flow = model?.flows.find((f) => f.id === flowId);
  const pendingCount = suggestions.filter((s) => s.status === 'pending').length;
  const warnCount = lint.filter((i) => i.severity !== 'info').length;

  // Sidebar git colours: A added, M changed, and a dot on the parents of either.
  const treeChanges = useMemo(() => {
    const out: Record<string, 'added' | 'changed' | 'inside'> = {};
    if (!pendingDiff || !liveModel || rev) return out;
    const byId = new Map(liveModel.elements.map((e) => [e.id, e]));
    const ends = new Map(liveModel.relationships.map((r) => [r.id, [r.from, r.to]]));
    pendingDiff.elements.added.forEach((i) => (out[i.id] = 'added'));
    pendingDiff.elements.changed.forEach((i) => (out[i.id] ??= 'changed'));
    const r = pendingDiff.relationships;
    [...r.added, ...r.changed].forEach((i) => ends.get(i.id)?.forEach((id) => (out[id] ??= 'changed')));
    for (const id of Object.keys(out))
      for (let p = byId.get(id)?.parent; p; p = byId.get(p)?.parent) out[p] ??= 'inside';
    return out;
  }, [pendingDiff, liveModel, rev]);
  const selectedDiff = selected ? view?.diff?.nodes[selected] : undefined;
  const selectedInfo = useMemo(() => {
    const e = selected ? model?.elements.find((x) => x.id === selected) : undefined;
    return e ? { id: e.id, name: e.name, kind: e.kind } : null;
  }, [selected, model]);

  const openElement = (id: string) => {
    if (model?.contexts?.some((c) => c.id === id)) return navigate(`domain:${id}`);
    const e = model?.elements.find((x) => x.id === id);
    if (!e) return;
    if (e.kind === 'system') navigate(`containers:${id}`);
    else if (e.kind === 'container') navigate(`components:${id}`);
  };

  // Search results: open the view an element or term is drawn in, then select it.
  const reveal = (view: string, id: string) => {
    navigate(view);
    setSelected(id);
    toInspect();
    setFocus((f) => ({ id, view, n: (f?.n ?? 0) + 1 }));
  };
  const revealElement = (e: Element) =>
    reveal(e.kind === 'container' ? `containers:${e.parent}` : e.kind === 'component' ? `components:${e.parent}` : 'landscape', e.id);
  const revealTerm = (t: Term) => reveal(t.context ? `domain:${t.context}` : 'contextmap', t.id);
  // Centre it in the open view if it is drawn there, else open its own view.
  const revealHere = (id: string) => {
    const e = model?.elements.find((x) => x.id === id);
    const t = model?.terms?.find((x) => x.id === id);
    if (view?.key === viewKey && layout?.nodes.some((n) => n.node.id === id)) reveal(viewKey, id);
    else if (e) revealElement(e);
    else if (t) revealTerm(t);
    else reveal('contextmap', id);
  };

  // The chat agent's `show` tool: like search, plus an explicit view. Returns
  // what happened, so the agent cannot report a selection that failed.
  const show = (target?: string, id?: string): string => {
    if (!id) {
      if (target) navigate(target);
      return target ? `opened ${target}` : 'nothing to show';
    }
    const e = model?.elements.find((x) => x.id === id);
    const t = model?.terms?.find((x) => x.id === id);
    const c = model?.contexts?.find((x) => x.id === id);
    if (!e && !t && !c) return `nothing has the id "${id}"; use an id from \`speculos show\``;
    if (target) reveal(target, id);
    else revealHere(id);
    return `showing ${id}`;
  };

  const downloadSvg = () => {
    const svg = canvas.current?.exportSvg();
    if (!svg) return;
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    a.download = `${viewKey.replace(':', '-')}.svg`;
    a.click();
  };

  const copyMermaid = async () => {
    const seq = flow?.style === 'sequence';
    const text = await api.exportText('mermaid', viewKey, seq ? flow.id : undefined);
    await navigator.clipboard.writeText(text).catch(() => {});
    flash(`Mermaid ${seq ? 'sequence diagram' : 'flowchart'} copied to the clipboard`);
  };

  return (
    <div className="app" style={{ '--left-w': `${widths.left}px`, '--right-w': `${widths.right}px` } as React.CSSProperties}>
      <ResizeHandle side="left" onWidth={(w) => setWidths((s) => ({ ...s, left: w }))} />
      <ResizeHandle side="right" onWidth={(w) => setWidths((s) => ({ ...s, right: w }))} />
      <header className="topbar">
        <div className="brand">
          {/* Four speculoos for the four C4 levels: context, containers, components, code. */}
          <svg width="22" height="22" viewBox="0 0 32 32">
            <rect x="3.5" y="22.6" width="19.5" height="4.6" rx="1.4" fill="#8a4b18" /><rect x="3.5" y="22.6" width="19.5" height="4.6" rx="1.4" fill="none" stroke="#8a4b18" strokeWidth="1.7" strokeLinecap="round" strokeDasharray="0 2" /><rect x="5.3" y="16.2" width="19.5" height="4.6" rx="1.4" fill="#a5622a" /><rect x="5.3" y="16.2" width="19.5" height="4.6" rx="1.4" fill="none" stroke="#a5622a" strokeWidth="1.7" strokeLinecap="round" strokeDasharray="0 2" /><rect x="7.1" y="9.8" width="19.5" height="4.6" rx="1.4" fill="#bc773a" /><rect x="7.1" y="9.8" width="19.5" height="4.6" rx="1.4" fill="none" stroke="#bc773a" strokeWidth="1.7" strokeLinecap="round" strokeDasharray="0 2" /><rect x="8.9" y="3.4" width="19.5" height="4.6" rx="1.4" fill="#d08b4b" /><rect x="8.9" y="3.4" width="19.5" height="4.6" rx="1.4" fill="none" stroke="#d08b4b" strokeWidth="1.7" strokeLinecap="round" strokeDasharray="0 2" />
          </svg>
          <span>speculOS</span>
        </div>
        <div className="model-name" title={file}>
          {model?.name ?? '…'}
        </div>
        <nav className="crumbs">
          {view?.breadcrumbs.map((c, i) => (
            <span key={c.view}>
              {i > 0 && <span className="sep">›</span>}
              <a className={c.view === viewKey ? 'current' : ''} onClick={() => navigate(c.view)}>
                {c.label}
              </a>
            </span>
          ))}
        </nav>
        <div className="spacer" />
        {hasContexts && !domainView && (
          <button aria-pressed={group} className={`toggle${group ? ' on' : ''}`} title="Group elements by bounded context" aria-label="Group elements by bounded context" onClick={() => setGroup((g) => !g)}>
            <svg width="14" height="14" viewBox="0 0 24 24">
              <rect x="2.5" y="3.5" width="19" height="17" rx="6" fill="none" stroke="currentColor" strokeWidth="1.8" strokeDasharray="2 3" />
              <rect x="7" y="8.5" width="10" height="7" rx="2" fill="currentColor" opacity="0.6" />
            </svg>
            contexts
          </button>
        )}
        <button className="search-btn" title="Search (⌘K)" aria-label="Search (⌘K)" onClick={() => setSearching(true)}>
          Search<kbd>⌘K</kbd>
        </button>
        <button className="icon-btn" disabled={!undoable.undo || !!rev} title="Undo (⌘Z)" aria-label="Undo (⌘Z)" onClick={() => api.undo()}>↶</button>
        <button className="icon-btn" disabled={!undoable.redo || !!rev} title="Redo (⇧⌘Z)" aria-label="Redo (⇧⌘Z)" onClick={() => api.redo()}>↷</button>
        <button className="icon-btn" title="Download SVG" aria-label="Download SVG" onClick={downloadSvg}>⤓</button>
        <button className="icon-btn" title="Copy as Mermaid" aria-label="Copy as Mermaid" onClick={copyMermaid}>M</button>
        <button className="icon-btn" title={theme === 'light' ? 'Dark mode' : 'Light mode'} aria-label={theme === 'light' ? 'Dark mode' : 'Light mode'} onClick={() => setTheme((t) => (t === 'light' ? 'dark' : 'light'))}>
          {theme === 'light' ? '☾' : '☀'}
        </button>
        <span className={`conn ${connected ? 'up' : 'down'}`} title={connected ? 'Live' : 'Disconnected'} />
      </header>

      <aside className="left">
        <div className="views overview">
          <a className={`view-link${viewKey === 'building' ? ' active' : ''}`} onClick={() => navigate('building')}>
            <Icon name="system" size={13} color="var(--c-7c8aa5)" />
            Building
          </a>
          <a className={`view-link${viewKey === 'landscape' ? ' active' : ''}`} onClick={() => navigate('landscape')}>
            <Icon name="system" size={13} color="var(--c-7c8aa5)" />
            System landscape
          </a>
          {hasContexts && (
            <a className={`view-link${viewKey === 'contextmap' ? ' active' : ''}`} onClick={() => navigate('contextmap')}>
              <Icon name="map" size={13} color="var(--c-7c8aa5)" />
              Context map
            </a>
          )}
        </div>
        {model &&
          (
            [
              ['own', 'Systems', true],
              ['people', 'People', false],
              ['external', 'External systems', false],
            ] as [OutlineGroup, string, boolean][]
          ).map(([g, title, open]) => {
            const count = model.elements.filter((e) => !e.parent && inGroup(e, g)).length;
            return (
              count > 0 && (
                <Section key={g} id={g === 'own' ? 'model' : g} title={title} count={count} defaultOpen={open}>
                  <Outline group={g} model={model} selected={selected} viewKey={viewKey} paint={paint} onSelect={(id) => revealHere(id)} changes={treeChanges} onOpen={openElement} onNavigate={navigate} />
                </Section>
              )
            );
          })}
        {hasContexts && (
          <Section id="domain" title="Bounded contexts" count={model?.contexts?.length}>
            <div className="views">
              {dviews
                .filter((v) => v.depth > 0)
                .map((v) => (
                  <a key={v.view} className={`view-link${v.view === viewKey ? ' active' : ''}`} onClick={() => navigate(v.view)}>
                    <i className="ctx-dot" style={{ background: paint.contexts.get(v.view.slice(7)) }} />
                    {v.title}
                  </a>
                ))}
            </div>
          </Section>
        )}
        {model && model.flows.length > 0 && (
          <Section id="flows" title="Flows" count={model.flows.length}>
            <div className="views">
              {model.flows.map((f) => (
                <a
                  key={f.id}
                  className={`view-link${flowId === f.id ? ' active' : ''}`}
                  onClick={() => {
                    setFlowId(flowId === f.id ? '' : f.id);
                    setFlowStep(flowId === f.id ? 0 : 1);
                  }}
                >
                  <Icon name="queue" size={13} color="var(--c-fbbf24)" />
                  {f.name}
                </a>
              ))}
            </div>
          </Section>
        )}
      </aside>

      <main className="stage">
        {flow?.style === 'sequence' && view?.flow && model && (
          <Sequence steps={view.flow} nodes={view.nodes} model={model} paint={paint} step={flowStep} selected={selected} onStep={setFlowStep} onSelect={setSelected} />
        )}
        <Canvas ref={canvas} layout={layout} layoutKey={view?.key} viewKey={viewKey} paint={paint} selected={selected} flow={view?.flow} flowStep={flowStep} diff={view?.diff} onSelect={setSelected} onZoom={navigate} focus={focus} />
        {!PAGES.includes(viewKey) && <Elevator viewKey={viewKey} selected={selected} model={model} diff={rev ? null : pendingDiff} onNavigate={navigate} />}
        {viewKey === 'idea' && <IdeaBoard feature={current} />}
        {current && roomLevel && viewKey !== 'building' && (
          <>
            <RoomBar feature={current} level={roomLevel} mode={mode} onMode={setMode} onBuilding={() => navigate('building')} />
            <RoomTable feature={current} level={roomLevel} agents={agents} transcript={transcript} />
          </>
        )}
        {viewKey === 'building' && (
          <Building
            features={features}
            agents={agents}
            decisions={decisions}
            current={current?.number ?? null}
            onEnter={(f) => {
              setRide({ to: f.level, title: f.title });
              api.act({ do: 'switch', feature: f.number }).catch(report);
              setTab('floor');
            }}
          />
        )}
        {ride && <RideOverlay to={ride.to} title={ride.title} onDone={() => setRide(null)} />}
        {viewKey.startsWith('code:') && <CodeSpecs component={viewKey.slice(5)} decisions={decisions} model={model} />}
        {view && !(current && roomLevel) && (
          <div className="view-title">
            <h1>{view.title}</h1>
            <p>{view.subtitle}{lens !== 'all' ? ` · ${lens === 'current' ? 'as-is' : 'to-be'}` : ''}</p>
          </div>
        )}
        {viewError && <div className="view-error">{viewError}</div>}
        {rev && (
          <div className="rev-banner">
            Viewing commit <code>{rev.slice(0, 7)}</code>, read-only.
            <span className="mark added">added</span>
            <span className="mark changed">changed</span>
            <button className="btn small" onClick={() => setRev(null)}>Back to live</button>
          </div>
        )}
        {model && model.elements.length === 0 && (
          <div className="empty-state">
            <h2>An empty architecture</h2>
            <p>Add a system on the right, ask your coding agent to <code>/speculos</code> the codebase, or join the voice session and start talking.</p>
          </div>
        )}
        {flow && (
          <div className="flow-bar">
            <div className="flow-name">
              <Icon name="queue" size={14} color="var(--c-fbbf24)" /> {flow.name}
            </div>
            <button className="icon-btn" aria-label="Previous step" title="Previous step" onClick={() => setFlowStep((s) => Math.max(1, s - 1))}>‹</button>
            <div className="flow-step">
              <b>{flowStep}</b>/{flow.steps.length} {flow.steps[flowStep - 1]?.label ?? ''}
              {view?.flow && flow.style !== 'sequence' && flowStep > 0 && !view.flow[flowStep - 1]?.edge && <span className="muted"> (not visible in this view)</span>}
            </div>
            <button className="icon-btn" aria-label="Next step" title="Next step" onClick={() => setFlowStep((s) => Math.min(flow.steps.length, s + 1))}>›</button>
            <div className="seg-control" role="radiogroup" aria-label="Draw the flow as">
              {(['diagram', 'sequence'] as const).map((st) => (
                <button
                  key={st}
                  role="radio"
                  aria-checked={(flow.style ?? 'diagram') === st}
                  className={(flow.style ?? 'diagram') === st ? 'on' : ''}
                  disabled={!!rev}
                  onClick={() => api.ops([{ op: 'flow', id: flow.id, name: flow.name, description: flow.description, style: st, steps: flow.steps }]).catch(report)}
                >
                  {st}
                </button>
              ))}
            </div>
            <button className="icon-btn" aria-label="Close flow" title="Close flow" onClick={() => (setFlowId(''), setFlowStep(0))}>×</button>
          </div>
        )}
        {domainView ? (
          <div className="legend">
            {viewKey === 'contextmap' ? (
              <>
                {(['core', 'supporting', 'generic'] as const).map((t) => (
                  <span key={t}>
                    <i className={`sub-swatch ${t}`} />
                    {SUBDOMAIN_LABEL[t]}
                  </span>
                ))}
                <span className="sep" />
                <span>
                  <b className="ud u">U</b> upstream
                </span>
                <span>
                  <b className="ud d">D</b> downstream
                </span>
                <span className="muted">OHS open host · PL published language · CF conformist · ACL anticorruption layer</span>
              </>
            ) : (
              <>
                {(['domain-event', 'command', 'aggregate', 'policy', 'read-model', 'entity', 'value-object', 'role'] as const).map((k) => (
                  <span key={k}>
                    <i className="sticky" style={{ background: TERM_COLORS[k] }} />
                    {TERM_LABEL[k]}
                  </span>
                ))}
                <span className="sep" />
                <span>
                  <svg width="26" height="10"><line x1="0" y1="5" x2="18" y2="5" stroke="var(--c-8b9ab5)" strokeWidth="1.6" /><path d="M18,1 L25,5 L18,9 Z" fill="var(--c-0b1020)" stroke="var(--c-8b9ab5)" strokeWidth="1.2" /></svg>is a
                </span>
                <span>
                  <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="var(--c-b9a3ff)" strokeWidth="1.6" strokeDasharray="2 4" strokeLinecap="round" /></svg>translation
                </span>
              </>
            )}
          </div>
        ) : (
        <div className="legend">
          {effectiveColorBy === 'level' &&
            (['person', 'system', 'container', 'component'] as const).map((k) => (
              <span key={k}>
                <i style={{ background: LEVEL[k] }} />
                {k}
              </span>
            ))}
          {effectiveColorBy === 'context' &&
            (model?.contexts ?? []).map((c) => (
              <span key={c.id} className="ctx-legend" title={`${c.name}: open its language`} onClick={() => navigate(`domain:${c.id}`)}>
                <i style={{ background: paint.contexts.get(c.id) }} />
                {c.name}
              </span>
            ))}
          {(effectiveColorBy === 'level' || effectiveColorBy === 'context') && (
            <span>
              <i style={{ background: EXTERNAL }} />
              external
            </span>
          )}
          <span className="sep" />
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="var(--c-8b9ab5)" strokeWidth="1.6" /></svg>sync
          </span>
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="var(--c-8b9ab5)" strokeWidth="1.6" strokeDasharray="5 4" /></svg>async
          </span>
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="var(--c-8b9ab5)" strokeWidth="1.6" strokeDasharray="1.5 4" strokeLinecap="round" /></svg>data
          </span>
          <span>
            <i className="ring" style={{ borderColor: STATUS.proposed }} />
            proposed
          </span>
        </div>
        )}
        {view && view.nodes.length === 0 && (viewKey === 'contextmap' || viewKey.startsWith('domain:')) && (
          <div className="canvas-empty">
            {viewKey === 'contextmap' ? (
              <>
                <b>No bounded contexts yet.</b> A bounded context is a part of the domain where words have one meaning, usually owned by one team. Add one from the Language tab, or ask the chat agent.
              </>
            ) : (
              <>
                <b>No terms in this context yet.</b> Add the words this team uses from the Language tab.
              </>
            )}
          </div>
        )}
        {view?.diff && (
          <div className="diff-legend">
            <span className="muted">{rev ? 'Changes in this commit' : 'Uncommitted changes and suggestions'}</span>
            <span><i className="sw added" />added</span>
            <span><i className="sw changed" />changed</span>
            <span><i className="sw removed" />removed</span>
          </div>
        )}
        {toast && <div className="toast">{toast}</div>}
        <ModeratorVoice settings={settings} />
        <Search
          open={searching}
          onOpenChange={setSearching}
          model={model}
          views={[...views, ...dviews]}
          onView={navigate}
          onElement={revealElement}
          onTerm={revealTerm}
          onFlow={(id) => (setFlowId(id), setFlowStep(1))}
        />
      </main>

      {/* Manual: arrow keys only move focus, because leaving the Session tab ends the microphone stream. */}
      <Tabs.Root asChild value={tab} onValueChange={(t) => setTab(t as Tab)} activationMode="manual">
      <aside className="right">
        <Tabs.List className="tabs" aria-label="Panels">
          {agentUrl && <Tabs.Trigger value="chat">Chat</Tabs.Trigger>}
          <Tabs.Trigger value="inspect">Inspect</Tabs.Trigger>
          <Tabs.Trigger value="language">Language</Tabs.Trigger>
          <span className="tabs-gap" />
          <Tabs.Trigger value="floor" title="The floor's spec, gate and crew">Floor</Tabs.Trigger>
          <Tabs.Trigger value="decisions">Decisions</Tabs.Trigger>
          <Tabs.Trigger value="voice" title="The feature, the conversation and its suggestions">
            Session
            {pendingCount > 0 && <span className="badge">{pendingCount}</span>}
          </Tabs.Trigger>
          <Tabs.Trigger value="issues" className="icon-tab" title="Issues" aria-label="Issues">
            <Icon name="alert" size={15} />
            {warnCount > 0 && <span className="badge warn">{warnCount}</span>}
          </Tabs.Trigger>
          <Tabs.Trigger value="history" className="icon-tab" title="History" aria-label="History">
            <Icon name="history" size={15} />
          </Tabs.Trigger>
        </Tabs.List>
        <div className="tab-body">
          <ReadOnlyArea on={!!rev}>
          <Tabs.Content value="inspect">
            {selectedDiff && <NodeDiff name={view?.nodes.find((n) => n.id === selected)?.name ?? selected ?? ''} c={selectedDiff} />}
            {model && selectedDiff?.change !== 'removed' && <Inspector model={model} id={selected} view={viewKey} paint={paint} onSelect={setSelected} onOpen={openElement} onNavigate={navigate} />}
          </Tabs.Content>
          <Tabs.Content value="language">
            {model && <LanguagePanel model={model} paint={paint} view={viewKey} selected={selected} onSelect={(id) => (setSelected(id), toInspect())} onNavigate={navigate} />}
          </Tabs.Content>
          <Tabs.Content value="voice"><VoicePanel model={model} settings={settings} transcript={transcript} suggestions={suggestions}
              busy={[
                ...(thinking ? ['SpeculOS is thinking…'] : []),
                // Only after a question: ordinary pauses need no explanation.
                ...(unanswered && transcript.filter((t) => t.source !== 'speculos' && !t.source.startsWith('agent:')).at(-1)?.text.includes('?')
                  ? [`No expert answers: ${unanswered}`]
                  : []),
                ...agents
                  .filter((a) => a.run.status === 'running')
                  .map((a) => {
                    if (a.agent.id === 'moderator') return 'Moderator is choosing who answers…';
                    const p = a.run.progress;
                    if (!p) return `${a.agent.name} is ${a.agent.on.includes('conversation') ? 'answering' : 'working'}…`;
                    const left = p.left_ms == null ? '' : ` · about ${Math.max(1, Math.round(p.left_ms / 60000))} min left`;
                    return `${a.agent.name}: ${p.done} of ${p.parts.length} parts done${p.current ? ` · ${p.current}` : ''}${left}`;
                  }),
              ]}
              header={<FeatureBar
            feature={[...features].reverse().find((f) => f.status === 'open') ?? null}
            viewKey={viewKey}
            decisions={decisions}
            agents={agents}
            thinking={thinking}
            reviewing={reviewing}
            session={sessions.filter((x) => !x.ended).at(-1) ?? null}
          />} /></Tabs.Content>
          <Tabs.Content value="floor">
            <FloorPanel feature={current} level={roomLevel ?? current?.level ?? null} agents={agents} settings={settings} />
          </Tabs.Content>
          <Tabs.Content value="decisions">
            <DecisionsPanel decisions={decisions} model={model} onOpen={openElement} onSelect={(id) => (revealHere(id), toInspect())} />
          </Tabs.Content>
          <Tabs.Content value="issues">
            <Issues issues={lint} onSelect={(id) => (setSelected(id), toInspect())} />
          </Tabs.Content>
          </ReadOnlyArea>
          <Tabs.Content value="history">
            <HistoryPanel refresh={`${version}:${gitTick}`} rev={rev} diff={revState?.diff ?? null} remote={remote} onPick={(r) => (setRev(r), setSelected(null))} onSelect={revealHere} />
          </Tabs.Content>
          {/* Kept mounted so the conversation survives switching tabs. */}
          {agentUrl && (
            <Tabs.Content value="chat" forceMount className="chat-wrap" hidden={tab !== 'chat'}>
              <ChatPanel url={agentUrl} view={viewKey} viewTitle={view?.title} selected={selectedInfo} lens={lens} rev={rev} onShow={show} onError={flash} />
            </Tabs.Content>
          )}
        </div>
      </aside>
      </Tabs.Root>
    </div>
  );
}

const DEFAULT_WIDTH = { left: 248, right: 380 };

/** A drag handle on a side panel's inner edge. Double-click resets the width. */
function ResizeHandle({ side, onWidth }: { side: 'left' | 'right'; onWidth: (w: number) => void }) {
  const [on, setOn] = useState(false);
  const width = (x: number) => {
    const w = side === 'left' ? x : window.innerWidth - x;
    // Keep the canvas usable: at most 60% of the window per panel.
    return Math.round(Math.max(200, Math.min(w, window.innerWidth * 0.6)));
  };
  return (
    <div
      className={`resize resize-${side}${on ? ' on' : ''}`}
      title="Drag to resize, double-click to reset"
      onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), setOn(true))}
      onPointerMove={(e) => on && onWidth(width(e.clientX))}
      onPointerUp={() => setOn(false)}
      onDoubleClick={() => onWidth(DEFAULT_WIDTH[side])}
    />
  );
}
