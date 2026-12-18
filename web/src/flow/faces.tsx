// Faces, lamps and line icons: people (with a state dot), cats, agents and the moderator.
import { useState } from 'react';
import type { Level, ModeratorStyle } from '../types';
import { FLOOR_NAME, hueOf, initials, modImg, type Lamp, type PersonState } from './util';

const PATHS: Record<string, string> = {
  mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M5 11a7 7 0 0 0 14 0 M12 18v3',
  stop: 'M7 7h10v10H7z',
  send: 'M4 12l16-8-6 16-2-7z',
  shield: 'M12 3l8 3v6c0 4.5-3.4 8-8 9-4.6-1-8-4.5-8-9V6z',
  gear: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z',
  layers: 'M12 3l9 5-9 5-9-5z M3 13l9 5 9-5',
  check: 'M5 12l5 5 9-10',
  close: 'M6 6l12 12 M18 6L6 18',
  left: 'M15 6l-6 6 6 6',
  right: 'M9 6l6 6-6 6',
  up: 'M12 19V5 M6 11l6-6 6 6',
  down: 'M12 5v14 M6 13l6 6 6-6',
  plus: 'M12 5v14 M5 12h14',
  spark: 'M12 3v4 M12 17v4 M3 12h4 M17 12h4 M6 6l2.5 2.5 M15.5 15.5L18 18 M6 18l2.5-2.5 M15.5 8.5L18 6',
  cat: 'M5 20v-8l-1-7 5 3h6l5-3-1 7v8z M9.5 13h.01 M14.5 13h.01 M11 16h2',
  chart: 'M4 20h16 M6 16l4-5 4 3 5-7',
  doc: 'M6 3h8l5 5v13H6z M14 3v5h5 M9 13h7 M9 17h5',
  moon: 'M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z',
};
export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 16, className }: { name: IconName; size?: number; className?: string }) {
  return (
    <svg className={`fw-icon${className ? ` ${className}` : ''}`} width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

const LAMP_SAYS: Record<Lamp, string> = { on: 'done', here: 'here now', wait: 'waits for a person', bad: 'blocked', off: 'not yet' };
export function Lamps({ lamps, floors, small }: { lamps: Lamp[]; floors: Level[]; small?: boolean }) {
  return (
    <span className={`fw-lamps${small ? ' sm' : ''}`}>
      {lamps.map((s, i) => (
        <span key={floors[i]} className={`fw-lamp ${s}`} title={`${FLOOR_NAME[floors[i]]}: ${LAMP_SAYS[s]}`} />
      ))}
    </span>
  );
}

const STATE_SAYS: Record<PersonState, string> = { in: 'in the session', invited: 'invited', cat: 'sent their cat', not: 'not needed here' };
export function Face({ name, state, small, me }: { name: string; state?: PersonState; small?: boolean; me?: boolean }) {
  const title = `${name}${me ? ' (you)' : ''}${state ? ` · ${STATE_SAYS[state]}` : ''}`;
  return (
    <span className={`fw-face${state === 'not' ? ' not' : ''}`} title={title}>
      {state === 'cat' ? (
        <span className={`fw-ag fw-cat${small ? ' sm' : ''}`}>
          <Icon name="cat" size={small ? 13 : 16} />
        </span>
      ) : (
        <span className={`fw-av ${hueOf(name)}${small ? ' sm' : ''}${me ? ' me' : ''}`}>{initials(name)}</span>
      )}
      {state && <i className={`fw-sdot ${state}`} />}
    </span>
  );
}
export const AgentFace = ({ name, small }: { name: string; small?: boolean }) => (
  <span className={`fw-ag${small ? ' sm' : ''}`} title={`${name} (agent)`}>
    <Icon name="spark" size={small ? 12 : 15} />
  </span>
);
/** The moderator: the style's photo when it is there (local only, not in git), else its initial. */
export function ModFace({ style, small }: { style: ModeratorStyle; small?: boolean }) {
  const [missing, setMissing] = useState<string | null>(null);
  if (missing === style) {
    return (
      <span className={`fw-av fw-modav${small ? ' sm' : ''}`} title={`Moderator · ${style}`}>
        {style.slice(0, 1).toUpperCase()}
      </span>
    );
  }
  return (
    <img className={`fw-modimg${small ? ' sm' : ''}`} src={modImg(style)} alt="Moderator" title={`Moderator · ${style}`} onError={() => setMissing(style)} />
  );
}

/** The gate as a ring: how much is ready. */
export function Ring({ ok, of, size = 44 }: { ok: number; of: number; size?: number }) {
  const r = size / 2 - 4;
  const c = 2 * Math.PI * r;
  const done = of ? ok / of : 0;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="fw-ring" aria-label={`${ok} of ${of} ready`}>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--f-soft)" strokeWidth={5} />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke={done === 1 ? 'var(--f-ok)' : 'var(--f-accent)'}
        strokeWidth={5}
        strokeLinecap="round"
        strokeDasharray={`${c * done} ${c}`}
        transform={`rotate(-90 ${size / 2} ${size / 2})`}
      />
      <text x="50%" y="50%" dominantBaseline="central" textAnchor="middle" fontSize={size * 0.27} fontWeight={700} fill="var(--f-ink)">
        {ok}/{of}
      </text>
    </svg>
  );
}
