import { api } from './api';
import type { Diff } from './api';
import type { Kind, Model } from './types';
import './elevator.css';

type Floor = 'landscape' | 'context' | 'containers' | 'components' | 'code';
const FLOORS: { key: Floor; label: string }[] = [
  { key: 'landscape', label: 'Landscape' },
  { key: 'context', label: 'System context' },
  { key: 'containers', label: 'Containers' },
  { key: 'components', label: 'Components' },
  { key: 'code', label: 'Code' },
];
// Which element kinds a floor's change badge counts. Context shows the same
// elements as the landscape, so it gets no badge of its own.
const BADGE_KINDS: Partial<Record<Floor, Kind[]>> = {
  landscape: ['person', 'system'],
  containers: ['container'],
  components: ['component'],
};

/** The C4 floor of a view key, or null for views that are not C4 levels. */
const LEVEL_OF: Record<Floor, string> = { landscape: 'context', context: 'context', containers: 'container', components: 'component', code: 'code' };

export function floorOf(viewKey: string): Floor | null {
  const f = viewKey.split(':')[0];
  return FLOORS.some((x) => x.key === f) ? (f as Floor) : null;
}

/**
 * Where each floor leads from here. The system and container in focus come
 * from the open view (going up) or the selection (going down), falling back to
 * the other one.
 */
export function targets(viewKey: string, selected: string | null, model: Model): Record<Floor, { view?: string; why?: string }> {
  const byId = new Map(model.elements.map((e) => [e.id, e]));
  const [, arg] = viewKey.split(':');
  const here = floorOf(viewKey);
  // System and container implied by an element id.
  const scope = (id?: string | null) => {
    const e = id ? byId.get(id) : undefined;
    if (!e) return {};
    if (e.kind === 'system') return { system: e.id };
    if (e.kind === 'container') return { system: e.parent, container: e.id };
    if (e.kind === 'component') return { system: e.parent ? byId.get(e.parent)?.parent : undefined, container: e.parent, component: e.id };
    return {};
  };
  const path = here === 'landscape' ? {} : scope(arg);
  const sel = scope(selected);
  const rank = (f: Floor) => FLOORS.findIndex((x) => x.key === f);
  const pick = (f: Floor) => (here && rank(f) > rank(here) ? { ...path, ...sel } : { ...sel, ...path });
  const hasKids = (id: string, kind: Kind) => model.elements.some((e) => e.parent === id && e.kind === kind);
  const name = (id: string) => byId.get(id)?.name ?? id;

  const ctx = pick('context').system;
  const sys = pick('containers').system;
  const con = pick('components').container;
  const comp = pick('code').component;
  return {
    landscape: { view: 'landscape' },
    context: ctx ? { view: `context:${ctx}` } : { why: 'Select a system first' },
    containers: !sys
      ? { why: 'Select a system first' }
      : hasKids(sys, 'container')
        ? { view: `containers:${sys}` }
        : { why: `${name(sys)} has no containers yet` },
    components: !con
      ? { why: 'Select a container first' }
      : hasKids(con, 'component')
        ? { view: `components:${con}` }
        : { why: `${name(con)} has no components yet` },
    code: comp ? { view: `code:${comp}` } : { why: 'Select a component first' },
  };
}

/** Changes per floor in the diff against the last commit (elements only). */
function badges(diff: Diff | null, model: Model): Partial<Record<Floor, number>> {
  if (!diff) return {};
  const kind = new Map(model.elements.map((e) => [e.id, e.kind]));
  const out: Partial<Record<Floor, number>> = {};
  // ponytail: removed elements are gone from the live model, so their kind is unknown and they are not counted.
  for (const i of [...diff.elements.added, ...diff.elements.changed, ...diff.elements.removed]) {
    const k = kind.get(i.id);
    const f = (Object.keys(BADGE_KINDS) as Floor[]).find((f) => k && BADGE_KINDS[f]!.includes(k));
    if (f) out[f] = (out[f] ?? 0) + 1;
  }
  return out;
}

/** The C4 levels as floors of a lift: where the open view is, and where you can go. */
export function Elevator({ viewKey, selected, model, diff, onNavigate }: {
  viewKey: string;
  selected: string | null;
  model: Model | null;
  diff: Diff | null;
  onNavigate: (view: string) => void;
}) {
  const here = floorOf(viewKey);
  if (!here || !model || model.elements.length === 0) return null;
  const to = targets(viewKey, selected, model);
  const count = badges(diff, model);
  return (
    <nav className="elevator" aria-label="C4 level">
      {FLOORS.map(({ key, label }) => {
        const t = to[key];
        const n = count[key];
        const on = key === here;
        return (
          <button
            key={key}
            className={`floor${on ? ' on' : ''}`}
            aria-current={on ? 'location' : undefined}
            title={on ? `You are here: ${label}` : `Go to ${label}`}
            // Nothing selected: the room goes there, into what the feature is about.
            onClick={() => !on && (t.view ? onNavigate(t.view) : api.act({ do: 'level', level: LEVEL_OF[key] }).catch(() => undefined))}
          >
            <i className="car" />
            <span className="label">{label}</span>
            {n ? <span className="changes" title={`${n} uncommitted change${n === 1 ? '' : 's'} at this level`}>{n}</span> : null}
          </button>
        );
      })}
    </nav>
  );
}
