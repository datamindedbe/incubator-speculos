import type { Lens, Settings, View } from './types';

// Every feature has its own room: calls made from a feature's page carry its number,
// so the server acts on that feature and its moderator hears what was said there.
let roomFeature: number | null = null;
/** The feature whose room this page is; null on pages of no one feature. */
export function setRoomFeature(n: number | null | undefined) {
  roomFeature = n ?? null;
}
export function getRoomFeature() {
  return roomFeature;
}
const plainFetch = window.fetch.bind(window);
window.fetch = (input: RequestInfo | URL, init?: RequestInit) => {
  const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
  if (roomFeature == null || !/^(\/|https?:\/\/[^/]+\/)api\//.test(url.replace(location.origin, ''))) return plainFetch(input, init);
  const headers = new Headers(init?.headers ?? (input instanceof Request ? input.headers : undefined));
  headers.set('x-speculos-feature', String(roomFeature));
  return plainFetch(input, { ...init, headers });
};

async function json<T>(r: Response): Promise<T> {
  const body = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error((body as { error?: string }).error ?? r.statusText);
  return body as T;
}

export const api = {
  view: (view: string, lens: Lens, flow?: string, group?: string, rev?: string, base?: string) =>
    fetch(
      `/api/view?view=${encodeURIComponent(view)}&lens=${lens}${flow ? `&flow=${encodeURIComponent(flow)}` : ''}${group ? `&group=${group}` : ''}${rev ? `&rev=${rev}` : '&pending=1'}${base ? `&base=${encodeURIComponent(base)}` : ''}`,
    ).then(json<View>),
  info: () => fetch('/api/info').then(json<{ file: string; remote?: string | null; agent?: string | null }>),
  gitLog: () => fetch('/api/git/log').then(json<Commit[]>),
  gitModel: (rev: string) => fetch(`/api/git/model?rev=${encodeURIComponent(rev)}`).then(json<{ model: import('./types').Model; lint: import('./types').Issue[] }>),
  gitDiff: (q: { rev?: string; from?: string; to?: string }) => fetch(`/api/git/diff?${new URLSearchParams(q as Record<string, string>)}`).then(json<Diff>),
  ops: (ops: unknown[], source = 'web') =>
    fetch('/api/ops', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ops, source }) }).then(
      json<{ changes: string[] }>,
    ),
  undo: () => fetch('/api/undo', { method: 'POST' }).then(json),
  redo: () => fetch('/api/redo', { method: 'POST' }).then(json),
  decide: (id: number, accept: boolean) => fetch(`/api/suggestions/${id}/${accept ? 'accept' : 'reject'}`, { method: 'POST' }).then(json),
  settings: (s: Settings) =>
    fetch('/api/settings', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(s) }).then(json<Settings>),
  say: (text: string, speaker: string) =>
    fetch('/api/transcript', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ text, speaker, source: 'keyboard' }),
    }).then(json),
  setDecisionStatus: (number: number, status: import('./types').DecisionStatus) =>
    fetch(`/api/decisions/${number}`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ status }) }).then(json),
  /** One track action (see crates/speculos/src/tracks.rs); `track` 0 starts one. */
  track: (track: number, action: Record<string, unknown>) =>
    fetch(track ? `/api/tracks/${track}` : '/api/tracks', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action) }).then(
      json<{ track?: import('./types').Track; said: string; next?: string }>,
    ),
  act: (action: Record<string, unknown>) =>
    fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(action) }).then(json),
  agents: () => fetch('/api/agents').then(json<import('./types').AgentInfo[]>),
  activity: (feature: number) => fetch(`/api/features/${feature}/activity`).then(json<import('./types').Activity>),
  promote: (number: number, why?: string) => fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'promote', number, why }) }).then(json),
  demote: (number: number) => fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'demote', number }) }).then(json),
  nameSpeaker: (source: string, speakerId: string, name: string) =>
    fetch('/api/speaker', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ source, speakerId, name }) }).then(json),
  /** One floor's spec against `since`: `gate` (default), `commit`, or a git revision. */
  specDiff: (feature: number, floor: import('./types').Level, since = 'gate') =>
    fetch(`/api/features/${feature}/specs/${floor}/diff?since=${encodeURIComponent(since)}`).then(json<import('./types').SpecDiff>),
  /** The Diff view's tabs: spec per floor, architecture since HEAD, code. */
  featureDiff: (feature: number, since = 'gate') =>
    fetch(`/api/features/${feature}/diff?since=${encodeURIComponent(since)}`).then(json<import('./types').FeatureDiff>),
  featureFiles: (feature: number) => fetch(`/api/features/${feature}/files`).then(json<import('./types').FeatureFile[]>),
  featureFile: (feature: number, path: string) =>
    fetch(`/api/features/${feature}/files/${path.split('/').map(encodeURIComponent).join('/')}`).then(json<import('./types').FeatureFileText>),
  /** Saves a file when it is still `base` (the hash read); a 409 returns the file as it is now. */
  saveFeatureFile: async (feature: number, path: string, text: string, base?: string, by?: string): Promise<{ ok: true; hash: string } | { conflict: true; hash: string; text: string }> => {
    const r = await fetch(`/api/features/${feature}/files/${path.split('/').map(encodeURIComponent).join('/')}`, {
      method: 'PUT',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ text, base, by }),
    });
    if (r.status === 409) {
      const b = (await r.json()) as { hash: string; text: string };
      return { conflict: true, hash: b.hash, text: b.text };
    }
    return json<{ ok: true; hash: string }>(r);
  },
  editDecision: (number: number, edit: import('./types').DecisionEdit) =>
    fetch(`/api/decisions/${number}`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(edit) }).then(json),
  /** Add, remove or rewrite an item of a floor's spec section. */
  specItem: (a: { feature?: number; level?: import('./types').Level; section: string; add?: string; remove?: string; replace?: { old: string; new: string } }) =>
    fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'spec', ...a }) }).then(json),
  /** A view of the shared model with a feature's proposed architecture; nodes and edges carry `change`. */
  featureView: (view: string, feature: number | 'main', lens: Lens = 'all') =>
    fetch(`/api/view?view=${encodeURIComponent(view)}&lens=${lens}&pending=1&feature=${feature}`).then(json<View>),
  /** Model operations; `target`: `main` (the shared model), `feature:<n>`, or `auto` (default). */
  opsTo: (ops: unknown[], target: string, source = 'web') =>
    fetch('/api/ops', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ops, source, target }) }).then(
      json<{ changes: string[]; version: number; feature: number | null }>,
    ),
  mergeArchitecture: (feature?: number) =>
    fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'architecture.merge', feature }) }).then(json),
  discardArchitecture: (feature?: number) =>
    fetch('/api/act', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'architecture.discard', feature }) }).then(json),
  /** The ADRs with the features that break them. */
  rules: () => fetch('/api/rules').then(json<import('./types').RuleInfo[]>),
  exportText: (format: string, view?: string, flow?: string) =>
    fetch(`/api/export?format=${format}${view ? `&view=${encodeURIComponent(view)}` : ''}${flow ? `&flow=${encodeURIComponent(flow)}` : ''}`).then((r) => r.text()),
};

export interface Commit {
  rev: string;
  short: string;
  author: string;
  date: string;
  subject: string;
}

export interface DiffItem {
  id: string;
  name: string;
  fields?: string[];
}

export interface DiffSection {
  added: DiffItem[];
  removed: DiffItem[];
  changed: DiffItem[];
}

export interface Diff {
  model: string[];
  elements: DiffSection;
  relationships: DiffSection;
  flows: DiffSection;
  contexts: DiffSection;
  contextMap: DiffSection;
  terms: DiffSection;
}

export type ServerMessage =
  | { type: 'hello'; file: string; state: ModelMessage; settings: Settings; suggestions: import('./types').Suggestion[]; transcript: import('./types').Segment[]; sharedView?: string; decisions?: import('./types').Decision[]; features?: import('./types').Feature[]; sessions?: import('./types').Session[]; reviewing?: number | null; tracks?: import('./types').TracksMessage }
  | ModelMessage
  | { type: 'segment'; segment: import('./types').Segment }
  | { type: 'transcript'; transcript: import('./types').Segment[] }
  | { type: 'decisions'; decisions: import('./types').Decision[] }
  | { type: 'features'; features: import('./types').Feature[] }
  | { type: 'sessions'; sessions: import('./types').Session[] }
  | { type: 'agents' }
  | { type: 'agentRuns'; runs: Record<string, import('./types').AgentInfo['run']> }
  | import('./types').TracksMessage
  | { type: 'thinking'; on: boolean; feature?: number | null }
  | { type: 'reviewing'; reviewing: number }
  | { type: 'suggestions'; suggestions: import('./types').Suggestion[] }
  | { type: 'navigate'; view: string; speaker?: string }
  | { type: 'settings'; settings: Settings }
  | { type: 'git'; message: string }
  | { type: 'error'; message: string }
  | import('./tts').TtsChunk
  | { type: 'tts.end'; id: number; ok: boolean };

export interface ModelMessage {
  type: 'model';
  version: number;
  model: import('./types').Model;
  lint: import('./types').Issue[];
  source: string;
  changes: string[];
  canUndo: boolean;
  canRedo: boolean;
  /** The room's feature's proposed architecture, when it has one or designs one. */
  overlay?: import('./types').Overlay | null;
}

/** Reconnecting WebSocket to the server's live hub. */
export function connect(onMessage: (m: ServerMessage) => void, onStatus: (up: boolean) => void): { send: (v: unknown) => void; close: () => void } {
  let ws: WebSocket | null = null;
  let closed = false;
  let retry = 500;
  const open = () => {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    ws = new WebSocket(`${proto}://${location.host}/api/ws`);
    ws.onopen = () => {
      retry = 500;
      onStatus(true);
    };
    ws.onmessage = (e) => onMessage(JSON.parse(e.data));
    ws.onclose = () => {
      onStatus(false);
      if (!closed) setTimeout(open, (retry = Math.min(retry * 2, 8000)));
    };
  };
  open();
  return {
    send: (v) => ws?.readyState === WebSocket.OPEN && ws.send(JSON.stringify(v)),
    close: () => {
      closed = true;
      ws?.close();
    },
  };
}

/** Show an error in the app's toast (App listens for this event). */
export const report = (e: unknown) => window.dispatchEvent(new CustomEvent('speculos:error', { detail: e instanceof Error ? e.message : String(e) }));
