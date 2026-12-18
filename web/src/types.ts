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
  /** In a feature's view: what its proposed architecture does to this node. */
  change?: OverlayChange;
  /** Changes at lower levels inside this node. */
  inside?: number;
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
  /** In a feature's view: what its proposed architecture does to this edge. */
  change?: OverlayChange;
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
  /** The feature whose room it was said in. */
  feature?: number;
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
  /** feature: a decision record (DR) of one feature; architecture: an ADR, a house rule. Default feature. */
  scope?: 'feature' | 'architecture';
  /** Why the moderator thinks this DR binds other features and should become an ADR. */
  promoteSuggested?: string;
  /** Who suggested the promotion (an agent's name). */
  promoteSuggestedBy?: string;
}

export type Level = 'idea' | 'domain' | 'context' | 'container' | 'component' | 'code';
export const LEVELS: Level[] = ['idea', 'domain', 'context', 'container', 'component', 'code'];

export type Outcome = 'passed' | 'failed' | 'not-run';

/** A spec after its checks: what is wrong with it, and how its scenarios did in the last test run. */
export interface SpecReport {
  id: string;
  title: string;
  owner: string;
  why: string;
  errors: string[];
  requirements: { id: string; text: string; outcome: Outcome; scenarios: { name: string; steps: string[]; outcome: Outcome }[] }[];
}

/** One floor of a feature: who fills its roles, and its gate. */
export interface FloorInfo {
  level: Level;
  roles: string[];
  /** Role to a person's name, `proxy:Name`, or an agent id. */
  crew: Record<string, string>;
  /** The gate's checklist; `needed` says what it takes to tick off an open item. */
  gate: { what: string; ok: boolean; needed?: string }[];
  /** Gate items still open ("1 left"). */
  gateLeft?: number;
  /** The moderator's agenda for this floor. */
  agenda?: AgendaItem[];
  /** What the floor discusses now, a summary so far, and the recommendations, kept by the moderator. */
  focus?: {
    topic: string;
    summary: string;
    recommendations: { by: string; text: string }[];
    /** Artifacts the moderator proposes for the floor; one with a source is made. */
    artifacts?: { kind: string; title: string; node?: string; why?: string; source?: string }[];
  };
  /** False when features skip this floor (the `floors` setting). */
  on?: boolean;
}

export interface AgendaItem {
  item: string;
  who: string;
  done: boolean;
}

/** Someone asked to join a floor, in person or by sending their cat. */
export interface Invite {
  feature: number;
  level?: Level | null;
  person: string;
  why: string;
  cat: boolean;
  at: number;
}

/** A proposal to send a feature back to a floor, waiting for a person. */
export interface SendBack {
  feature: number;
  floor: Level;
  reason: string;
  proposedBy: string;
  from?: Level | null;
  at: number;
}

export type ModeratorStyle = 'jessy' | 'wim' | 'kris' | 'adrian';

/** The Code floor's dry run: what opening the draft pull request would do. */
export interface PrPreview {
  branch: string;
  command: string;
  body: string;
}

export interface CodeArtifact {
  kind: 'pr' | string;
  url: string;
  status: 'in-review' | string;
  branch?: string;
}

/** What the Implementer built: `features/<feature>/code.json`. */
export interface CodeRecord {
  branch: string;
  worktree: string;
  base: string;
  commits: string[];
  diffStat: string;
  summary: string;
  testsPassed?: boolean | null;
  ms: number;
  tokens: number;
}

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
  issue?: string;
  branch?: string;
  pr?: string;
  crew?: Partial<Record<Level, Record<string, string>>>;
  floors?: FloorInfo[];
  /** The specs the feature adds or changes. */
  specs?: SpecReport[];
  invites?: Invite[];
  sendBack?: SendBack | null;
  /** ADRs this feature breaks, as the rules guard last said. */
  violations?: number;
  /** Operations in the feature's proposed architecture (`architecture.ops.json`). */
  architectureOps?: number;
  /** The Code floor's dry run: the branch and the `gh pr create --draft` command it would run. */
  prPreview?: PrPreview | null;
  /** What the Code floor made, e.g. the draft pull request. */
  artifacts?: CodeArtifact[];
  /** What the Implementer built on the Code floor. */
  code?: CodeRecord;
  /** What the feature cost so far, in €. */
  spend?: Spend;
}

/** What a feature cost so far, in €: people for their time in the room, agents for their tokens. */
export interface Spend {
  people: number;
  agents: number;
  total: number;
  /** Some agent cost is a guess: a model without a known price. */
  estimated: boolean;
}

/** What people and agents cost (settings). */
export interface Rates {
  peopleEurPerDay: number;
  hoursPerDay: number;
  usdToEur: number;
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
    /** The last run's latency in ms and tokens used. */
    ms?: number;
    tokens?: { prompt: number; completion: number };
  };
}

export interface Settings {
  interpreter: 'off' | 'rules' | 'llm' | 'hybrid' | 'claude';
  autoApply: boolean;
  ollamaUrl: string;
  ollamaModel: string;
  voiceUrl: string;
  /** How the moderator runs the room (style) and speaks out loud (ElevenLabs). */
  moderator?: { style: ModeratorStyle; voice: boolean; voiceId: string };
  /** The floors features stop at; the others are skipped. */
  floors?: Level[];
  /** Quiet time in ms before the moderator and the agents answer (default 1200). */
  pauseMs?: number;
  /** Speak every agent's turns out loud, each with its own voice (text is always shown). */
  voice?: { agents: boolean };
  /** What people and agents cost, for the spend on features. */
  rates?: Rates;
  /** What the server offers; read-only. */
  offers?: { localVoiceUrl: string; scribeVoiceUrl?: string | null; llm: string; tts?: boolean };
  /** The Code floor's code repository; read-only. */
  code?: { repo?: string | null; remote: string; dryRun: boolean; github?: string | null };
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

/** One line of a feature's activity (GET /api/features/{n}/activity). */
export interface ActivityEvent {
  /** ISO 8601 UTC. */
  t: string;
  actor: string;
  kind: 'turn' | 'agent' | 'decision' | 'gate' | 'move' | 'invite' | 'promote' | 'tts' | 'spec' | 'action';
  floor?: Level | null;
  text: string;
  /** Agent run latency, or a person's (estimated) speaking time. */
  ms?: number;
  tokens?: number;
}

/** What happened on one floor of a feature. */
export interface ActivityFloor {
  floor: Level;
  entered?: string | null;
  /** Null while the feature is still on this floor. */
  left?: string | null;
  /** Times the feature came to this floor. */
  laps: number;
  humanSeconds: number;
  agentTokens: number;
  agentMs: number;
  people: string[];
  agents: string[];
  /** How long the room was on this floor, over all laps. */
  roomSeconds?: number;
  peopleEur?: number;
  agentEur?: number;
  estimated?: boolean;
}

export interface Activity {
  feature: number;
  events: ActivityEvent[];
  floors: ActivityFloor[];
  /** laps: times the feature came back to a floor it had left. */
  totals: {
    humanSeconds: number;
    agentTokens: number;
    agentMs: number;
    laps: number;
    elapsedSeconds: number;
    roomSeconds?: number;
    peopleEur?: number;
    agentEur?: number;
    eur?: number;
    estimated?: boolean;
  };
  rates?: Rates;
}

export interface DiffLine {
  op: 'add' | 'del' | 'same';
  text: string;
}

/** GET /api/features/{n}/specs/{floor}/diff */
export interface SpecDiff {
  floor: Level;
  since: string;
  /** What `old` is: `gate`, `commit`, a revision, or `empty` when there was none. */
  base: string;
  old: string;
  new: string;
  hunks: DiffLine[];
  added: number;
  removed: number;
}

/** GET /api/features/{n}/diff */
export interface FeatureDiff {
  feature: number;
  since: string;
  spec: { floor: Level; on: boolean; base: string; added: number; removed: number }[];
  /** `since: "main"`: the shared model against it with the feature's proposed architecture. */
  architecture: {
    since: string;
    added: number;
    removed: number;
    changed: number;
    diff: import('./api').Diff;
    ops?: number;
    conflicts?: OverlayConflict[];
    /** Line diff of the model files as they would be written (changed lines with 3 around). */
    text?: { added: number; removed: number; hunks: DiffLine[] };
  };
  code: { from: string; files: number; added: number; removed: number; diff: string };
}

export type FeatureFileKind = 'spec' | 'decisions' | 'scenarios' | 'log' | 'doc';

/** GET /api/features/{n}/files */
export interface FeatureFile {
  path: string;
  kind: FeatureFileKind;
  editable: boolean;
}

/** GET /api/features/{n}/files/{path} */
export interface FeatureFileText {
  path: string;
  kind: FeatureFileKind;
  editable: boolean;
  hash: string;
  text: string;
}

/** PUT /api/decisions/{n}: every field optional; an empty section string drops it. */
export interface DecisionEdit {
  status?: DecisionStatus;
  title?: string;
  scope?: 'feature' | 'architecture';
  context?: string;
  decision?: string;
  contract?: string;
  consequences?: string;
  body?: string;
  by?: string;
  why?: string;
}

/** How a feature's proposed architecture changes a node or edge; `null`: unchanged. */
export type OverlayChange = 'added' | 'changed' | 'removed' | null;

/** An operation of a feature's proposal that no longer applies to the shared model. */
export interface OverlayConflict {
  index: number;
  op: string;
  error: string;
}

/** `overlay` of the model message: the room's feature's proposed architecture, or null. */
export interface Overlay {
  feature: number;
  /** True while new operations go to this feature (it is on a floor that designs architecture). */
  active: boolean;
  ops: number;
  changes: string[];
  conflicts: OverlayConflict[];
  diff: import('./api').Diff;
  /** The shared model with the proposal on top. */
  model: Model;
}

/** GET /api/rules: one ADR and the features that break it. */
export interface RuleInfo {
  adr: number;
  title: string;
  scope: 'feature' | 'architecture';
  status: DecisionStatus;
  violations: { feature: number; floor: Level | null; why: string; since: string }[];
}

/* Tracks (crates/speculos-core/src/track.rs): a feature implemented stage by stage. */
export type TrackLevel = 'context' | 'container' | 'component' | 'code';
export const TRACK_LEVELS: TrackLevel[] = ['context', 'container', 'component', 'code'];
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
export interface TrackArtifact { number: number; node: string; level: TrackLevel; kind: ArtifactKind; title: string; by: string; source: string; unblocks?: number; before?: string; date: string }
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
