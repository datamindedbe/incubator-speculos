import type { FlowHighlight, Model, ViewNode } from './types';
import { accent, type Paint } from './theme';
import { FONT } from './layout';

const COL = 190;
const ROW = 54;
const HEAD = 56;
const TOP = 96; // below the view title

interface Props {
  steps: FlowHighlight[];
  nodes: ViewNode[];
  model: Model;
  paint: Paint;
  step: number;
  selected: string | null;
  onStep: (n: number) => void;
  onSelect: (id: string) => void;
}

/** A flow as a sequence diagram: participants across the top, one arrow per step going down. */
export function Sequence({ steps, nodes, model, paint, step, selected, onStep, onSelect }: Props) {
  const ids: string[] = [];
  for (const s of steps) for (const id of [s.from, s.to]) if (!ids.includes(id)) ids.push(id);
  const node = (id: string) => nodes.find((n) => n.id === id);
  const name = (id: string) => node(id)?.name ?? model.elements.find((e) => e.id === id)?.name ?? id;
  const color = (id: string) => {
    const n = node(id) ?? model.elements.find((e) => e.id === id);
    return n ? accent(n, paint) : 'var(--muted)';
  };
  const x = (id: string) => 40 + ids.indexOf(id) * COL + COL / 2;
  // Self-step labels run to the right of their lifeline, so leave room for the longest one.
  const width = Math.max(80 + ids.length * COL, ...steps.filter((s) => s.from === s.to).map((s) => x(s.from) + 56 + (s.label?.length ?? 0) * 7));

  const head = TOP + HEAD; // the sticky header: room for the view title, then the participant boxes
  const body = 30 + steps.length * ROW + 120; // bottom room so the flow bar does not cover the last step

  return (
    <div className="sequence">
      <svg className="seq-head" width={width} height={head} fontFamily={FONT}>
        {ids.map((id) => (
          <g key={id} className="seq-participant" onClick={() => onSelect(id)}>
            <rect x={x(id) - COL / 2 + 10} y={TOP} width={COL - 20} height={HEAD - 10} rx={10} fill="var(--c-0f1729)" stroke={color(id)} strokeWidth={selected === id ? 2.5 : 1.4} />
            <text x={x(id)} y={TOP + (HEAD - 10) / 2 + 5} textAnchor="middle" fill="var(--text)" fontSize={13} fontWeight={650}>
              <title>{name(id)}</title>
              {name(id).length > 22 ? `${name(id).slice(0, 21)}…` : name(id)}
            </text>
          </g>
        ))}
      </svg>
      <svg width={width} height={body} fontFamily={FONT}>
        <defs>
          <marker id="seq-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
            <path d="M0,0 L10,5 L0,10 z" fill="context-stroke" />
          </marker>
        </defs>
        {ids.map((id) => (
          <line key={id} x1={x(id)} x2={x(id)} y1={0} y2={body - 100} stroke="var(--line-2)" strokeDasharray="4 4" />
        ))}
        {steps.map((s, i) => {
          const y = 30 + i * ROW + ROW / 2;
          const current = step === s.index;
          const stroke = current ? 'var(--amber)' : 'var(--muted)';
          const a = x(s.from);
          const b = x(s.to);
          const self = s.from === s.to;
          const labelX = self ? a + 36 : (a + b) / 2;
          return (
            <g key={s.index} className="seq-step" onClick={() => onStep(s.index)}>
              <rect x={0} y={y - ROW / 2} width={width} height={ROW} fill="transparent" />
              {self ? (
                <path d={`M${a},${y - 8} h28 v16 h-26`} fill="none" stroke={stroke} strokeWidth={current ? 2 : 1.4} markerEnd="url(#seq-arrow)" />
              ) : (
                <line x1={a} x2={b + (b > a ? -2 : 2)} y1={y} y2={y} stroke={stroke} strokeWidth={current ? 2 : 1.4} markerEnd="url(#seq-arrow)" />
              )}
              <circle cx={a} cy={y} r={10} fill={current ? 'var(--amber)' : 'var(--c-241d0b)'} stroke="var(--amber)" />
              <text x={a} y={y + 4} textAnchor="middle" fontSize={11} fontWeight={700} fill={current ? 'var(--c-17140a)' : 'var(--amber)'}>
                {s.index}
              </text>
              {s.label && (
                <text x={labelX} y={y - 8} textAnchor={self ? 'start' : 'middle'} fontSize={12} fill={current ? 'var(--text)' : 'var(--muted)'} fontWeight={current ? 600 : 400}>
                  {s.label}
                </text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
}
