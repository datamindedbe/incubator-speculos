// Made-up data for the room prototype (#/room). Nothing here reaches the server.

export type StageKey = 'context' | 'container' | 'component' | 'code';
export type GateKey = 'stakeholders' | 'proposals' | 'decisions' | 'spec';
export type GateState = 'open' | 'active' | 'passed';
export type Stance = 'in' | 'out' | 'unasked';

export const STAGES: { key: StageKey; label: string }[] = [
  { key: 'context', label: 'Context' },
  { key: 'container', label: 'Container' },
  { key: 'component', label: 'Component' },
  { key: 'code', label: 'Code' },
];

export const GATES: { key: GateKey; label: string; hint: string }[] = [
  { key: 'stakeholders', label: 'Stakeholders', hint: 'Each proxy read the previous spec and said whether it takes part.' },
  { key: 'proposals', label: 'Proposed decisions', hint: 'Who takes part listed the decisions this stage has to make.' },
  { key: 'decisions', label: 'Decisions made', hint: 'Every proposed decision is accepted, rejected or handed to agents.' },
  { key: 'spec', label: 'Spec', hint: 'The spec of this stage, the input of the next one.' },
];

export interface Participant {
  id: string;
  name: string;
  kind: 'person' | 'agent';
  role: string;
  /** What the proxy answers when the moderator asks, per stage. */
  answers: Partial<Record<StageKey, { stance: 'in' | 'out'; why: string }>>;
}

export interface DecisionRecord {
  id: string;
  stage: StageKey;
  title: string;
  by: string;
  status: 'proposed' | 'accepted' | 'rejected' | 'agents';
  adr: boolean;
}

export interface Artifact {
  id: string;
  node: string;
  stage: StageKey;
  kind: 'screenshot' | 'video' | 'erd' | 'diff';
  title: string;
  by: string;
  /** What it unblocks. */
  unblocks?: string;
  body?: string;
}

export interface Stage {
  key: StageKey;
  view: string;
  /** The part of the view that matters at this stage. */
  nodes: string[];
  /** The same part as a sequence: who calls whom, in order. */
  steps: { from: string; to: string; label: string }[];
  gates: Record<GateKey, GateState>;
  spec?: string;
  uncertain?: string[];
}

export interface Track {
  id: string;
  title: string;
  intake: { epic: { key: string; title: string; body: string }; story: { key: string; title: string; body: string } };
  stages: Stage[];
  participants: Participant[];
  decisions: DecisionRecord[];
  artifacts: Artifact[];
  transcript: { speaker: string; text: string }[];
}

const all = (s: GateState): Record<GateKey, GateState> => ({ stakeholders: s, proposals: s, decisions: s, spec: s });

export const TRACK: Track = {
  id: 'spec-12',
  title: 'Reviewable artifacts on the diagram',
  intake: {
    epic: {
      key: 'SPEC-12',
      title: 'Review a feature by what it produced',
      body: 'Reviewers (product, security, UX) cannot judge a feature from decision records alone. They want to see what was built: screens, data changes, code.',
    },
    story: {
      key: 'SPEC-31',
      title: 'As a reviewer I open a node and see its artifacts',
      body: 'Given a track, when I select a node on the diagram, I see the screenshots, videos, ERD diffs and code diffs made for that node, newest first, with who made them.',
    },
  },
  stages: [
    {
      key: 'context',
      view: 'context:speculos',
      nodes: ['speculos', 'architect', 'developer', 'participant', 'agent', 'git'],
      steps: [
        { from: 'participant', to: 'speculos', label: 'reviews a track' },
        { from: 'agent', to: 'speculos', label: 'adds an artifact' },
        { from: 'speculos', to: 'git', label: 'stores it with the model' },
      ],
      gates: all('passed'),
      spec: 'Reviewers use SpeculOS to see artifacts. Coding agents add them. Artifacts live in the git repository next to the model; nothing new outside the system.',
    },
    {
      key: 'container',
      view: 'containers:speculos',
      nodes: ['web', 'server', 'core', 'model-file', 'decision-records', 'implementation-agent', 'git', 'participant'],
      steps: [
        { from: 'implementation-agent', to: 'git', label: 'commits screenshot + diff' },
        { from: 'participant', to: 'web', label: 'selects a node' },
        { from: 'web', to: 'server', label: 'GET /api/artifacts?node=web' },
        { from: 'server', to: 'model-file', label: 'reads speculos/artifacts/' },
        { from: 'server', to: 'web', label: 'artifact list' },
      ],
      gates: { stakeholders: 'passed', proposals: 'passed', decisions: 'active', spec: 'open' },
      uncertain: ['Do videos belong in git, or only a link?', 'How large may a screenshot be?'],
    },
    {
      key: 'component',
      view: 'components:web',
      nodes: ['web-canvas', 'web-inspector', 'web-decisions', 'chat-panel', 'server'],
      steps: [
        { from: 'web-canvas', to: 'web-inspector', label: 'node selected' },
        { from: 'web-inspector', to: 'server', label: 'fetch artifacts' },
        { from: 'web-inspector', to: 'web-decisions', label: 'link to the decision it unblocks' },
      ],
      gates: all('open'),
    },
    {
      key: 'code',
      view: 'components:server',
      nodes: ['server-api', 'server-git', 'server-decisions', 'model-file'],
      steps: [
        { from: 'server-api', to: 'server-git', label: 'list files at HEAD' },
        { from: 'server-git', to: 'model-file', label: 'read artifacts/<node>/' },
      ],
      gates: all('open'),
    },
  ],
  participants: [
    {
      id: 'moderator',
      name: 'Moderator',
      kind: 'agent',
      role: 'Runs the gates',
      answers: { context: { stance: 'in', why: 'Always.' }, container: { stance: 'in', why: 'Always.' }, component: { stance: 'in', why: 'Always.' }, code: { stance: 'in', why: 'Always.' } },
    },
    {
      id: 'jan',
      name: 'Jan',
      kind: 'person',
      role: 'Product owner',
      answers: {
        context: { stance: 'in', why: 'Owns the epic.' },
        container: { stance: 'in', why: 'Wants to see where artifacts live.' },
        component: { stance: 'out', why: 'Trusts the architect here.' },
        code: { stance: 'out', why: 'Reviews the result, not the code.' },
      },
    },
    {
      id: 'mathias',
      name: 'Mathias',
      kind: 'person',
      role: 'Architect',
      answers: {
        context: { stance: 'in', why: 'New data in the repository.' },
        container: { stance: 'in', why: 'New API on the server.' },
        component: { stance: 'in', why: 'Inspector gets a new part.' },
        code: { stance: 'out', why: 'Agents can do this level.' },
      },
    },
    {
      id: 'security',
      name: 'Security reviewer',
      kind: 'agent',
      role: 'Proxy for security',
      answers: {
        context: { stance: 'in', why: 'Artifacts may contain secrets.' },
        container: { stance: 'in', why: 'A new endpoint serves files.' },
        component: { stance: 'out', why: 'No new trust boundary in the web app.' },
        code: { stance: 'in', why: 'Path handling in the file reader.' },
      },
    },
    {
      id: 'ux',
      name: 'UX reviewer',
      kind: 'agent',
      role: 'Proxy for UX',
      answers: {
        context: { stance: 'out', why: 'Nothing visible yet.' },
        container: { stance: 'in', why: 'Screenshots are the main artifact.' },
        component: { stance: 'in', why: 'How artifacts show in the inspector.' },
        code: { stance: 'out', why: 'Nothing visible.' },
      },
    },
    {
      id: 'data',
      name: 'Data steward',
      kind: 'agent',
      role: 'Proxy for data',
      answers: {
        context: { stance: 'out', why: 'No personal data.' },
        container: { stance: 'out', why: 'No new store.' },
        component: { stance: 'out', why: 'Not my area.' },
        code: { stance: 'out', why: 'Not my area.' },
      },
    },
    {
      id: 'implementer',
      name: 'Implementer',
      kind: 'agent',
      role: 'Builds artifacts',
      answers: {
        context: { stance: 'out', why: 'Nothing to build yet.' },
        container: { stance: 'in', why: 'Can build a prototype to settle the open points.' },
        component: { stance: 'in', why: 'Builds it.' },
        code: { stance: 'in', why: 'Builds it.' },
      },
    },
  ],
  decisions: [
    { id: 'DR-1', stage: 'context', title: 'Artifacts are stored in the repository, next to the model', by: 'Mathias', status: 'accepted', adr: true },
    { id: 'DR-2', stage: 'context', title: 'Only agents add artifacts in the first version', by: 'Jan', status: 'accepted', adr: false },
    { id: 'DR-3', stage: 'container', title: 'The server serves artifacts read-only at /api/artifacts', by: 'Mathias', status: 'accepted', adr: true },
    { id: 'DR-4', stage: 'container', title: 'Artifacts never contain secrets; the server refuses .env and key files', by: 'Security reviewer', status: 'proposed', adr: false },
    { id: 'DR-5', stage: 'container', title: 'Videos are links, not files in git', by: 'UX reviewer', status: 'proposed', adr: false },
  ],
  artifacts: [
    { id: 'a1', node: 'web', stage: 'container', kind: 'screenshot', title: 'Inspector with two artifacts', by: 'Implementer', unblocks: 'DR-5', body: 'inspector' },
    { id: 'a2', node: 'web', stage: 'container', kind: 'video', title: 'Selecting a node, 12 s', by: 'Implementer', unblocks: 'DR-5' },
    {
      id: 'a3',
      node: 'server',
      stage: 'container',
      kind: 'diff',
      title: 'GET /api/artifacts',
      by: 'Implementer',
      unblocks: 'DR-4',
      body: `--- a/crates/speculos/src/server.rs
+++ b/crates/speculos/src/server.rs
@@ -121,6 +121,7 @@
     .route("/suggestions", get(get_suggestions))
+    .route("/artifacts", get(get_artifacts))
     .route("/settings", get(get_settings).put(put_settings))
@@ -880,0 +881,9 @@
+async fn get_artifacts(State(s): State<Shared>, Query(q): Query<Node>) -> Json<Vec<Artifact>> {
+    let dir = s.lock().await.folder.join("artifacts").join(&q.node);
+    // Refuse anything that looks like a secret.
+    Json(artifacts::list(&dir).into_iter().filter(|a| !a.secret()).collect())
+}`,
    },
    {
      id: 'a4',
      node: 'model-file',
      stage: 'container',
      kind: 'erd',
      title: 'Artifact files next to the model',
      by: 'Implementer',
      body: `  speculos/
    model/
    decisions/
+   artifacts/
+     <node>/
+       2026-12-18-inspector.png
+       2026-12-18-inspector.md   (kind, by, unblocks)`,
    },
  ],
  transcript: [
    { speaker: 'Moderator', text: 'Container stage. Jan, Mathias, Security reviewer, UX reviewer and the Implementer take part. Proposed: DR-3, DR-4, DR-5.' },
    { speaker: 'Mathias', text: 'DR-3 is fine, read-only is enough for now.' },
    { speaker: 'Jan', text: 'Accept DR-3.' },
    { speaker: 'UX reviewer', text: 'Videos in git make the repository heavy. I propose links.' },
    { speaker: 'Mathias', text: 'Not sure. Let the Implementer try both and show us.' },
  ],
};

/**
 * Plays the example track into the running server through the track actions,
 * so it is real data: the context stage done, the container stage deciding.
 * Returns the new track's number. Promotes nothing, so no ADR is written.
 */
export async function seedExample(act: (track: number, a: Record<string, unknown>) => Promise<{ track?: { number: number } }>): Promise<number> {
  const t = TRACK;
  const n = (await act(0, { do: 'start', title: t.title, epic: t.intake.epic, stories: [t.intake.story] })).track!.number;
  const id = (name: string) => t.participants.find((p) => p.name === name)?.id ?? name.toLowerCase();
  for (const p of t.participants) await act(n, { do: 'join', id: p.id, name: p.name, kind: p.kind, role: p.role });
  for (const s of t.stages) await act(n, { do: 'show', level: s.key, view: s.view, nodes: s.nodes, steps: s.steps, uncertain: s.uncertain ?? [] });
  for (const level of ['context', 'container'] as const) {
    for (const p of t.participants) {
      const a = p.answers[level];
      if (a) await act(n, { do: 'answer', id: p.id, level, stance: a.stance, why: a.why });
    }
    await act(n, { do: 'pass', gate: 'stakeholders', level });
    const mine = t.decisions.filter((d) => d.stage === level);
    const numbers: number[] = [];
    for (const d of mine) {
      const r = await act(n, { do: 'propose', level, title: d.title, by: id(d.by) });
      numbers.push((r.track as unknown as { records: { number: number }[] }).records.at(-1)!.number);
    }
    await act(n, { do: 'pass', gate: 'proposals', level });
    for (const [i, d] of mine.entries()) if (d.status === 'accepted') await act(n, { do: 'decide', record: numbers[i], status: 'accepted' });
    if (level === 'context') {
      await act(n, { do: 'pass', gate: 'decisions', level });
      await act(n, { do: 'spec', level, text: t.stages[0].spec });
      await act(n, { do: 'pass', gate: 'spec', level });
      await act(n, { do: 'advance' });
    }
  }
  await act(n, { do: 'artifact', node: 'model-file', level: 'container', kind: 'erd-diff', title: 'Artifact files next to the model', by: 'implementer', source: 'speculos/artifacts/' });
  return n;
}
