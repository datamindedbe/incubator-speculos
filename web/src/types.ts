// Mirrors the JSON produced by speculos-core.

export type Kind = 'person' | 'system' | 'container' | 'component';
export type Status = 'existing' | 'proposed' | 'deprecated' | 'removed';
export type Interaction = 'sync' | 'async' | 'data';
export type Lens = 'all' | 'current' | 'target';

export interface Element {
  id: string;
  kind: Kind;
  name: string;
  type?: string;
  description?: string;
  technology?: string;
  /** Logo: a technology name or an image URL. */
  icon?: string;
  team?: string;
  status?: Status;
  external?: boolean;
  tags?: string[];
  parent?: string;
  /** Bounded context. */
  context?: string;
}

export type SubdomainType = 'core' | 'supporting' | 'generic';
export type ContextPattern =
  | 'partnership'
  | 'shared-kernel'
  | 'customer-supplier'
  | 'conformist'
  | 'anticorruption-layer'
  | 'open-host-service'
  | 'published-language'
  | 'separate-ways';
export type TermKind = 'concept' | 'entity' | 'value-object' | 'aggregate' | 'domain-event' | 'command' | 'policy' | 'service' | 'read-model' | 'role';
export const TERM_KINDS: TermKind[] = ['aggregate', 'entity', 'value-object', 'domain-event', 'command', 'policy', 'read-model', 'service', 'role', 'concept'];
export const CONTEXT_PATTERNS: ContextPattern[] = [
  'open-host-service',
  'published-language',
  'customer-supplier',
  'conformist',
  'anticorruption-layer',
  'partnership',
  'shared-kernel',
  'separate-ways',
];

export interface BoundedContext {
  id: string;
  name: string;
  type?: SubdomainType;
  description?: string;
  team?: string;
  namespace?: string;
}

export interface ContextRelation {
  upstream: string;
  downstream: string;
  patterns: ContextPattern[];
  description?: string;
}

export interface TermRelation {
  verb: string;
  to: string;
  cardinality?: string;
}

export interface Term {
  id: string;
  name: string;
  context?: string;
  kind?: TermKind;
  definition?: string;
  aliases?: string[];
  avoid?: string[];
  aggregate?: string;
  isA?: string;
  relations?: TermRelation[];
  mapsTo?: string[];
  implementedBy?: string[];
}

export interface Relationship {
  id: string;
  from: string;
  to: string;
  label?: string;
  technology?: string;
  interaction?: Interaction;
  status?: Status;
}

export interface FlowStep {
  from: string;
  to: string;
  label?: string;
}

export interface Flow {
  id: string;
  name: string;
  description?: string;
  /** How it is drawn: numbered arrows on the boxes (default) or a sequence diagram. */
  style?: 'diagram' | 'sequence';
  steps: FlowStep[];
}

export interface Model {
  name: string;
  description?: string;
  elements: Element[];
  relationships: Relationship[];
  flows: Flow[];
  namespace?: string;
  contexts?: BoundedContext[];
  context_map?: ContextRelation[];
  terms?: Term[];
}

export interface Issue {
  severity: 'error' | 'warning' | 'info';
  rule: string;
  target?: string;
  message: string;
}

export interface ViewNode extends Omit<Element, 'kind'> {
  /** person, system, container, component, context, term or aggregate (a boundary) */
  kind: Kind | 'context' | 'term' | 'aggregate';
  aliases?: string[];
  avoid?: string[];
  boundary?: string | null;
  isBoundary: boolean;
  childCount: number;
  zoom?: string | null;
}

export interface ViewEdge {
  id: string;
  from: string;
  to: string;
  label?: string | null;
  technology?: string | null;
  interaction: Interaction;
  status: Status;
  relationships: string[];
  derived: boolean;
  /** relationship, association, is-a, translation, context-map */
  edgeKind?: 'relationship' | 'association' | 'is-a' | 'translation' | 'context-map';
  upstream?: string[];
  downstream?: string[];
}

export interface FlowHighlight {
  index: number;
  edge?: string | null;
  from: string;
  to: string;
  label?: string | null;
}

export interface View {
  key: string;
  title: string;
  subtitle: string;
  lens: Lens;
  nodes: ViewNode[];
  edges: ViewEdge[];
  breadcrumbs: { view: string; label: string }[];
  parentView?: string | null;
  flow?: FlowHighlight[];
  /** Present when the view was diffed against a base revision. */
  diff?: ViewDiff;
}

/** How a node or edge differs from the base; `inside`: changes at a lower level. */
export type Change = 'added' | 'removed' | 'changed' | 'inside';
export interface NodeChange {
  change: Change;
  fields?: { field: string; old?: string | null; new?: string | null }[];
  inside?: number;
}
export interface ViewDiff {
  nodes: Record<string, NodeChange>;
  edges: Record<string, Change>;
}

export interface Segment {
  id: number;
  source: string;
  speaker: string;
  /** The diarizer's id for the voice; set in room mode. */
  speakerId?: string;
  text: string;
  at: number;
  /** A step of the room's agent: a tool call, or its reasoning. */
  tool?: { id?: string; name?: string; input?: unknown; result?: string; reasoning?: boolean };
}

export interface Suggestion {
  id: number;
  source: 'rules' | 'llm';
  speaker: string;
  text: string;
  summary: string[];
  ops: unknown[];
  status: 'pending' | 'applied' | 'rejected' | 'failed';
  error?: string;
  at: number;
  /** Set when the room decided something: deciding the suggestion records an ADR. */
  decision?: { title: string; context: string; decision: string; consequences: string };
}

export type DecisionStatus = 'proposed' | 'accepted' | 'rejected' | 'implementing' | 'implemented' | 'superseded';

/** An architecture decision record in speculos/decisions/. */
export interface Decision {
  number: number;
  file: string;
  title: string;
  status: DecisionStatus;
  date: string;
  deciders: string[];
  elements: string[];
  feature?: number;
  level?: Level;
  supersedes?: number[];
  session?: number;
  participants?: string[];
  body: string;
}

export type Level = 'context' | 'container' | 'component' | 'code';
export const LEVELS: Level[] = ['context', 'container', 'component', 'code'];

/** A feature request the room specs out, top down; in speculos/features/. */
export interface Feature {
  number: number;
  file: string;
  title: string;
  status: 'open' | 'done';
  level: Level;
  participants: Partial<Record<Level, string[]>>;
  delegated: Level[];
  why: string;
  what?: string;
  open?: Partial<Record<Level, string[]>>;
}

/** One meeting: who took part, which features it worked on. */
export interface Session {
  number: number;
  title: string;
  started: string;
  ended?: string;
  participants: string[];
  features: number[];
}

export interface AgentInfo {
  agent: { id: string; name: string; role: string; runtime: 'llm' | 'claude'; on: string[]; enabled: boolean; levels?: Level[] };
  run: {
    status: 'idle' | 'running' | 'done' | 'failed';
    log: string[];
    at: number;
    progress?: { parts: string[]; done: number; current?: string; started: number; left_ms?: number };
  };
}

export interface Settings {
  interpreter: 'off' | 'rules' | 'llm' | 'hybrid' | 'claude';
  autoApply: boolean;
  ollamaUrl: string;
  ollamaModel: string;
  voiceUrl: string;
  /** What the server offers; read-only. */
  offers?: { localVoiceUrl: string; scribeVoiceUrl?: string | null; llm: string };
}

export const ARCHETYPES: Record<Kind, string[]> = {
  person: ['person', 'team', 'role'],
  system: ['system'],
  container: ['service', 'webapp', 'mobile', 'desktop', 'cli', 'database', 'cache', 'queue', 'topic', 'storage', 'function', 'gateway', 'batch', 'file', 'library'],
  component: ['component', 'module', 'controller', 'repository', 'worker', 'ui', 'adapter', 'store'],
};

export function archetypeOf(e: { type?: string; kind: string }): string {
  if (e.type) return e.type;
  return ({ person: 'person', system: 'system', container: 'service', component: 'component' } as Record<string, string>)[e.kind] ?? e.kind;
}

/* Tracks (crates/speculos-core/src/track.rs): a feature implemented stage by stage. */
export type TrackLevel = 'context' | 'container' | 'component' | 'code';
export type GateKind = 'stakeholders' | 'proposals' | 'decisions' | 'spec';
export type GateState = 'open' | 'active' | 'passed';
export interface Ticket { key: string; title: string; body?: string; url?: string }
export interface Intake { epic?: Ticket; stories?: Ticket[] }
export interface Stage {
  level: TrackLevel;
  view?: string;
  nodes?: string[];
  steps?: FlowStep[];
  gates: { kind: GateKind; state: GateState }[];
  spec?: string;
  uncertain?: string[];
  delegated: boolean;
}
export interface TrackParticipant {
  id: string;
  name: string;
  kind: 'person' | 'agent';
  role: string;
  answers?: Partial<Record<TrackLevel, { stance: 'in' | 'out'; why: string }>>;
}
export type RecordStatus = 'proposed' | 'accepted' | 'rejected' | 'delegated';
export interface StageRecord { number: number; level: TrackLevel; title: string; by: string; status: RecordStatus; adr?: number; body?: string }
export type ArtifactKind = 'screenshot' | 'video' | 'erd-diff' | 'code-diff' | 'other';
export interface TrackArtifact { number: number; node: string; level: TrackLevel; kind: ArtifactKind; title: string; by: string; source: string; unblocks?: number; date: string }
export interface Track {
  number: number;
  title: string;
  status: 'open' | 'done';
  date: string;
  feature?: number;
  intake: Intake;
  stage: TrackLevel;
  stages: Stage[];
  participants: TrackParticipant[];
  records: StageRecord[];
  artifacts: TrackArtifact[];
}
/** The `tracks` message: every track, and the moderator's next step on each by number. */
export interface TracksMessage { type: 'tracks'; tracks: Track[]; next: Record<number, string> }
