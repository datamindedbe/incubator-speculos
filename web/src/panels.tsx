import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Collapsible } from 'radix-ui';
import { api, report } from './api';
import { Icon } from './icons';
import { LOGO_NAMES, LogoMark, logoFor } from './logos';
import { ContextInspector, highlight, lexicon, TermInspector } from './language';
import { accent, speakerColor, type Paint } from './theme';
import { ARCHETYPES, archetypeOf, type Element, type Interaction, type Issue, type Kind, type Model, type Segment, type Settings, type Status, type Suggestion } from './types';
import { Caret, Checkbox, ConfirmButton, Field, Select, TextField } from './ui';
import { startVoice, type VoiceMode, type VoiceSession } from './voice';


/* ---------------------------------------------------------------- outline */

/** A sidebar section that folds away and remembers it. */
export function Section({ id, title, count, defaultOpen = true, children }: { id: string; title: string; count?: number; defaultOpen?: boolean; children: React.ReactNode }) {
  const key = `speculos.section.${id}`;
  const [open, setOpen] = useState(() => (localStorage.getItem(key) ?? (defaultOpen ? '1' : '0')) === '1');
  useEffect(() => localStorage.setItem(key, open ? '1' : '0'), [key, open]);
  return (
    <Collapsible.Root open={open} onOpenChange={setOpen}>
      <Collapsible.Trigger className="section-title fold">
        <Caret />
        {title}
        {count !== undefined && <span className="count">{count}</span>}
      </Collapsible.Trigger>
      <Collapsible.Content>{children}</Collapsible.Content>
    </Collapsible.Root>
  );
}

/** The views an element opens: its context and containers, or its components. */
function elementViews(e: Element, hasKids: boolean): { view: string; icon: string; title: string }[] {
  if (e.kind === 'system' && !e.external) {
    const out = [{ view: `context:${e.id}`, icon: 'topic', title: 'Context view' }];
    if (hasKids) out.push({ view: `containers:${e.id}`, icon: 'service', title: 'Containers view' });
    return out;
  }
  if (e.kind === 'container' && hasKids) return [{ view: `components:${e.id}`, icon: 'component', title: 'Components view' }];
  return [];
}

/** Which top-level elements a tree shows. */
export type OutlineGroup = 'own' | 'people' | 'external';
export const inGroup = (e: Element, g: OutlineGroup) => (g === 'people' ? e.kind === 'person' : e.kind !== 'person' && (g === 'external') === !!e.external);

export function Outline({
  group,
  model,
  selected,
  viewKey,
  paint,
  onSelect,
  onOpen,
  onNavigate,
  changes,
}: {
  group: OutlineGroup;
  model: Model;
  selected: string | null;
  viewKey: string;
  paint: Paint;
  onSelect: (id: string) => void;
  onOpen: (id: string) => void;
  onNavigate: (view: string) => void;
  /** Uncommitted changes per element id, coloured like an editor's git status. */
  changes?: Record<string, 'added' | 'changed' | 'inside'>;
}) {
  // Folded by default; the path to the selection and to the open view unfolds.
  const [unfolded, setUnfolded] = useState<Record<string, boolean>>({});
  const byId = useMemo(() => new Map(model.elements.map((e) => [e.id, e])), [model]);
  const children = (p?: string) => model.elements.filter((e) => (e.parent ?? undefined) === p);
  const onPath = useMemo(() => {
    const s = new Set<string>();
    const climb = (id?: string) => {
      for (let e = id ? byId.get(id) : undefined; e?.parent; e = byId.get(e.parent)) s.add(e.parent);
    };
    climb(selected ?? undefined);
    const subject = viewKey.split(':')[1];
    if (subject && byId.has(subject)) (s.add(subject), climb(subject));
    return s;
  }, [selected, viewKey, byId]);

  const row = (e: Element, depth: number): React.ReactNode => {
    const kids = children(e.id);
    const open = unfolded[e.id] ?? onPath.has(e.id);
    const views = elementViews(e, kids.length > 0);
    const current = views.some((v) => v.view === viewKey);
    return (
      <div key={e.id}>
        <div
          className={`tree-row${selected === e.id ? ' active' : ''}${current ? ' current' : ''}`}
          style={{ paddingLeft: 10 + depth * 14 }}
          onClick={() => onSelect(e.id)}
          onDoubleClick={() => onOpen(e.id)}
          tabIndex={0}
          role="treeitem"
          aria-selected={selected === e.id}
          aria-expanded={kids.length ? open : undefined}
          onKeyDown={(ev) => {
            if (ev.target !== ev.currentTarget) return;
            if (ev.key === 'Enter') ev.shiftKey ? onOpen(e.id) : onSelect(e.id);
            else if (ev.key === 'ArrowRight' && kids.length) setUnfolded((u) => ({ ...u, [e.id]: true }));
            else if (ev.key === 'ArrowLeft' && kids.length) setUnfolded((u) => ({ ...u, [e.id]: false }));
            else return;
            ev.preventDefault();
          }}
        >
          <span className="twisty" onClick={(ev) => (ev.stopPropagation(), setUnfolded((u) => ({ ...u, [e.id]: !open })))}>
            {kids.length ? (open ? '▾' : '▸') : ''}
          </span>
          <Icon name={archetypeOf(e)} size={14} color={accent(e, paint)} />
          <span className={`tree-name${e.status === 'deprecated' ? ' strike' : ''}${changes?.[e.id] ? ` git-${changes[e.id]}` : ''}`}>{e.name}</span>
          {e.status && e.status !== 'existing' && <span className={`dot ${e.status}`} title={e.status} />}
          {views.length > 0 && (
            <span className="tree-views">
              {views.map((v) => (
                <button key={v.view} className={v.view === viewKey ? 'on' : ''} title={v.title} aria-label={v.title} onClick={(ev) => (ev.stopPropagation(), onNavigate(v.view))}>
                  <Icon name={v.icon} size={12} color="currentColor" />
                </button>
              ))}
            </span>
          )}
          {changes?.[e.id] && (
            <span className={`git-mark git-${changes[e.id]}`} title={changes[e.id] === 'inside' ? 'changes inside' : `uncommitted: ${changes[e.id]}`}>
              {changes[e.id] === 'added' ? 'A' : changes[e.id] === 'changed' ? 'M' : '•'}
            </span>
          )}
        </div>
        {open && kids.map((k) => row(k, depth + 1))}
      </div>
    );
  };

  return <div className="tree">{children(undefined).filter((e) => inGroup(e, group)).map((e) => row(e, 0))}</div>;
}

/* -------------------------------------------------------------- inspector */

/** Logo: a technology name (with suggestions from the bundled brands) or an image URL. */
function LogoField({ e, onCommit }: { e: Element; onCommit: (v: string) => void }) {
  const [v, setV] = useState(e.icon ?? '');
  useEffect(() => setV(e.icon ?? ''), [e.icon]);
  const logo = logoFor({ ...e, icon: v });
  const auto = !v.trim() && logo?.kind === 'icon' ? logo.slug : null;
  const commit = () => v !== (e.icon ?? '') && onCommit(v);
  return (
    <Field label="Logo">
      <div className="logo-field">
        <svg width={20} height={20} viewBox="0 0 20 20" aria-hidden>
          {logo && <LogoMark logo={logo} x={2} y={2} size={16} color="currentColor" />}
        </svg>
        <input
          value={v}
          list="logo-names"
          placeholder={auto ? `${auto} (from technology)` : 'python, postgresql, or an image URL'}
          onChange={(ev) => setV(ev.target.value)}
          onBlur={commit}
          onKeyDown={(ev) => ev.key === 'Enter' && (ev.target as HTMLInputElement).blur()}
        />
      </div>
      {v.trim() && !logo && <span className="field-hint">No logo called “{v.trim()}”. Use a name from the list or an image URL.</span>}
      <datalist id="logo-names">
        {LOGO_NAMES.map((n) => (
          <option key={n} value={n} />
        ))}
      </datalist>
    </Field>
  );
}

export function Inspector({
  model,
  id,
  view,
  paint,
  onSelect,
  onOpen,
  onNavigate,
}: {
  model: Model;
  id: string | null;
  view: string;
  paint: Paint;
  onSelect: (id: string | null) => void;
  onOpen: (id: string) => void;
  onNavigate: (view: string) => void;
}) {
  // nodes of grouped views and aggregate boundaries carry prefixed ids
  const real = id?.startsWith('agg:') ? id.slice(4) : id?.startsWith('ctx:') ? id.split(':').pop()! : id;
  const term = real ? model.terms?.find((t) => t.id === real) : undefined;
  if (term) return <TermInspector key={term.id} model={model} term={term} onSelect={onSelect} />;
  const context = real ? model.contexts?.find((c) => c.id === real) : undefined;
  if (context) return <ContextInspector key={context.id} model={model} context={context} paint={paint} onSelect={onSelect} onNavigate={onNavigate} />;
  const e = real ? model.elements.find((x) => x.id === real) : undefined;
  if (!e) return <AddElement model={model} view={view} onAdded={onSelect} />;
  const update = (set: Record<string, unknown>) => api.ops([{ op: 'update', target: e.id, set }]).catch(report);
  const name = (x: string) => model.elements.find((el) => el.id === x)?.name ?? x;
  const out = model.relationships.filter((r) => r.from === e.id);
  const inc = model.relationships.filter((r) => r.to === e.id);
  const kids = model.elements.filter((x) => x.parent === e.id);
  return (
    <div className="inspector">
      <div className="insp-head">
        <Icon name={archetypeOf(e)} size={18} color={accent(e, { ...paint, by: 'level' })} />
        <div>
          <div className="insp-kind">{e.kind}{e.parent ? ` in ${name(e.parent)}` : ''}</div>
          <div className="insp-id">#{e.id}</div>
        </div>
        {kids.length > 0 && (
          <button className="btn small" onClick={() => onOpen(e.id)}>
            Open ⤢
          </button>
        )}
      </div>
      <TextField label="Name" value={e.name} onCommit={(v) => update({ name: v })} />
      <div className="row2">
        <Field label="Type">
          <Select value={archetypeOf(e)} options={ARCHETYPES[e.kind]} placeholder={archetypeOf(e)} onChange={(type) => update({ type })} />
        </Field>
        <Field label="Status">
          <Select<Status> value={e.status ?? 'existing'} options={['existing', 'proposed', 'deprecated', 'removed']} onChange={(status) => update({ status })} />
        </Field>
      </div>
      <TextField label="Technology" value={e.technology} placeholder="e.g. Rust, axum" onCommit={(v) => update({ technology: v })} />
      {e.kind !== 'person' && <LogoField e={e} onCommit={(v) => update({ icon: v })} />}
      <TextField label="Description" value={e.description} multiline onCommit={(v) => update({ description: v })} />
      {(model.contexts ?? []).length > 0 && e.kind !== 'person' && (
        <Field label="Bounded context">
          <Select
            value={e.context ?? ''}
            options={[
              { value: '', label: paint.elementContext.get(e.id) && !e.context ? `inherited: ${model.contexts!.find((c) => c.id === paint.elementContext.get(e.id))?.name}` : '—' },
              ...model.contexts!.map((c) => ({ value: c.id, label: c.name })),
            ]}
            onChange={(context) => update({ context })}
          />
        </Field>
      )}
      <div className="row2">
        <TextField label="Team" value={e.team} onCommit={(v) => update({ team: v })} />
        {e.kind === 'system' && <Checkbox label="External" checked={!!e.external} onChange={(external) => update({ external })} />}
      </div>
      <div className="section-title">Relationships</div>
      <div className="rels">
        {out.map((r) => (
          <div key={r.id} className="rel">
            <span className="arrow">{r.interaction === 'async' ? '⇢' : '→'}</span>
            <a onClick={() => onSelect(r.to)}>{name(r.to)}</a>
            <span className="muted">{r.label}</span>
            <button className="x" title="Remove" aria-label="Remove" onClick={() => api.ops([{ op: 'unrelate', id: r.id }]).catch(report)}>×</button>
          </div>
        ))}
        {inc.map((r) => (
          <div key={r.id} className="rel">
            <span className="arrow">←</span>
            <a onClick={() => onSelect(r.from)}>{name(r.from)}</a>
            <span className="muted">{r.label}</span>
            <button className="x" title="Remove" aria-label="Remove" onClick={() => api.ops([{ op: 'unrelate', id: r.id }]).catch(report)}>×</button>
          </div>
        ))}
        {out.length + inc.length === 0 && <div className="muted small">Not connected yet.</div>}
      </div>
      <AddRelationship model={model} from={e} />
      <ConfirmButton question={`Remove ${e.name}${kids.length ? ' and everything inside it' : ''}?`} onConfirm={() => api.ops([{ op: 'remove', target: e.id }]).then(() => onSelect(null)).catch(report)}>
        Remove {e.kind}
      </ConfirmButton>
    </div>
  );
}

function AddRelationship({ model, from }: { model: Model; from: Element }) {
  const [to, setTo] = useState('');
  const [label, setLabel] = useState('');
  const [tech, setTech] = useState('');
  const [interaction, setInteraction] = useState<Interaction>('sync');
  const submit = () =>
    to &&
    api
      .ops([{ op: 'relate', from: from.id, to, label: label || undefined, technology: tech || undefined, interaction }])
      .then(() => (setTo(''), setLabel(''), setTech('')))
      .catch(report);
  return (
    <div className="add-rel">
      <Select
        label="Connect to"
        value={to}
        options={[{ value: '', label: 'Connect to…' }, ...model.elements.filter((x) => x.id !== from.id).map((x) => ({ value: x.id, label: `${x.name} (${x.kind})` }))]}
        onChange={setTo}
      />
      {to && (
        <>
          <input placeholder="Label, e.g. Places orders" value={label} onChange={(e) => setLabel(e.target.value)} />
          <div className="row2">
            <input placeholder="Technology" value={tech} onChange={(e) => setTech(e.target.value)} />
            <Select label="Interaction" value={interaction} options={['sync', 'async', 'data']} onChange={setInteraction} />
          </div>
          <button className="btn" onClick={submit}>Add relationship</button>
        </>
      )}
    </div>
  );
}

function AddElement({ model, view, onAdded }: { model: Model; view: string; onAdded: (id: string) => void }) {
  const [focusKind, focus] = view.includes(':') ? view.split(':') : ['landscape', ''];
  const defaultKind: Kind = focusKind === 'containers' ? 'container' : focusKind === 'components' ? 'component' : 'system';
  const [kind, setKind] = useState<Kind>(defaultKind);
  const [name, setName] = useState('');
  const [parent, setParent] = useState('');
  useEffect(() => {
    setKind(defaultKind);
    setParent(focusKind === 'containers' || focusKind === 'components' ? focus : '');
  }, [view]); // eslint-disable-line react-hooks/exhaustive-deps
  const parents = model.elements.filter((e) => (kind === 'container' ? e.kind === 'system' : kind === 'component' ? e.kind === 'container' : false));
  const submit = () =>
    name.trim() &&
    api
      .ops([{ op: 'add', kind, name, in: parent || undefined }])
      .then((r) => {
        setName('');
        const m = /\(([^)]+)\)$/.exec(r.changes[0] ?? '');
        if (m) onAdded(m[1]);
      })
      .catch(report);
  return (
    <div className="inspector">
      <div className="empty-hint">
        Select an element to inspect it. Double-click to zoom in. Or add something:
      </div>
      <div className="row2">
        <Select label="Kind" value={kind} options={['person', 'system', 'container', 'component']} onChange={setKind} />
        {parents.length > 0 && (
          <Select label="Inside" value={parent} options={[{ value: '', label: 'in…' }, ...parents.map((p) => ({ value: p.id, label: p.name }))]} onChange={setParent} />
        )}
      </div>
      <input placeholder={`New ${kind} name`} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && submit()} />
      <button className="btn" onClick={submit}>Add {kind}</button>
    </div>
  );
}

/* ----------------------------------------------------------------- issues */

export function Issues({ issues, onSelect }: { issues: Issue[]; onSelect: (id: string) => void }) {
  if (!issues.length) return <div className="empty-hint">No issues. The model is consistent.</div>;
  return (
    <div className="issues">
      {issues.map((i, n) => (
        <div key={n} className={`issue ${i.severity}`} onClick={() => i.target && onSelect(i.target)}>
          <span className="sev">{i.severity}</span>
          <span>{i.message}</span>
          <span className="rule">{i.rule}</span>
        </div>
      ))}
    </div>
  );
}

/* ------------------------------------------------------------------ voice */

export function VoicePanel({ model, settings, transcript, suggestions, header, busy = [] }: { model: Model | null; settings: Settings | null; transcript: Segment[]; suggestions: Suggestion[]; header?: ReactNode; busy?: string[] }) {
  const [showSettings, setShowSettings] = useState(false);
  const lex = useMemo(() => lexicon(model), [model]);
  const [name, setName] = useState(() => localStorage.getItem('speculos.name') ?? '');
  const [mode, setMode] = useState<VoiceMode>('room');
  const [status, setStatus] = useState<string>('idle');
  const [level, setLevel] = useState(0);
  const [text, setText] = useState('');
  // The voice being renamed: its segment id, and the name typed so far.
  const [naming, setNaming] = useState<{ seg: number; name: string } | null>(null);
  const session = useRef<VoiceSession | null>(null);
  const logRef = useRef<HTMLDivElement>(null);
  // Only the latest turns; older ones on request.
  const [shown, setShown] = useState(12);

  useEffect(() => localStorage.setItem('speculos.name', name), [name]);
  useEffect(() => () => session.current?.stop(), []);
  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight });
  }, [transcript.length, busy.length]);

  const toggle = async () => {
    if (session.current) {
      session.current.stop();
      session.current = null;
      setStatus('idle');
      setLevel(0);
      return;
    }
    if (!settings) return;
    try {
      session.current = await startVoice(settings.voiceUrl, mode === 'room' ? 'Room' : name || 'Guest', mode, {
        onLevel: setLevel,
        onStatus: (s, d) => setStatus((prev) => (s === 'closed' && prev.startsWith('error') ? prev : d ? `${s}: ${d}` : s)),
        onMessage: (m) => {
          if (m.type === 'error') setStatus(`error: ${m.error}`);
        },
      });
    } catch (e) {
      setStatus(`error: ${e instanceof Error ? e.message : e}`);
    }
  };

  const send = () => {
    if (!text.trim()) return;
    api.say(text, name || 'Keyboard').catch(report);
    setText('');
  };

  const pending = suggestions.filter((s) => s.status === 'pending' || s.status === 'failed');
  const live = session.current && status === 'live';

  return (
    <Collapsible.Root className="voice" open={showSettings} onOpenChange={setShowSettings}>
      {header}
      <div className="voice-join">
        <Select<VoiceMode>
          label="Microphone"
          title="Room: one microphone, many voices, speakers are told apart automatically. Personal: this microphone is you."
          value={mode}
          options={[{ value: 'room', label: 'Room microphone' }, { value: 'personal', label: 'My microphone' }]}
          onChange={setMode}
          disabled={!!session.current}
        />
        {mode === 'personal' && <input placeholder="Your name" value={name} onChange={(e) => setName(e.target.value)} disabled={!!session.current} />}
        <button className={`btn mic${live ? ' live' : ''}`} onClick={toggle}>
          <span className="meter" style={{ transform: `scaleY(${Math.min(1, level * 8)})` }} />
          {session.current ? 'Leave' : 'Join'}
        </button>
        <Collapsible.Trigger className="btn gear" title="Voice and interpreter settings" aria-label="Voice and interpreter settings">⚙</Collapsible.Trigger>
      </div>
      {(status !== 'idle' || showSettings) && (
        <div className={`voice-status small${status.startsWith('cannot reach') ? ' error' : ' muted'}`}>
          {status === 'idle'
            ? settings?.voiceUrl.includes('/api/voice')
              ? 'Voice is sent to ElevenLabs Scribe for transcription.'
              : 'Voice is processed locally by the speculOS voice service.'
            : status.startsWith('cannot reach') && !settings?.offers?.scribeVoiceUrl
              ? 'No ElevenLabs key: the server was started without ELEVENLABS_API_KEY, so it cannot transcribe. Restart it with the key set, or start the local voice service.'
              : status}
        </div>
      )}

      {settings && (
        <Collapsible.Content className="voice-settings">
          {settings.offers?.scribeVoiceUrl && (
            <Field label="Transcription">
              <Select
                value={settings.voiceUrl === settings.offers.scribeVoiceUrl ? 'scribe' : 'local'}
                options={[{ value: 'scribe', label: 'ElevenLabs Scribe (cloud)' }, { value: 'local', label: 'local voice service' }]}
                disabled={!!session.current}
                onChange={(v) => {
                  const o = settings.offers!;
                  api.settings({ ...settings, voiceUrl: v === 'scribe' ? o.scribeVoiceUrl! : o.localVoiceUrl }).catch(report);
                }}
              />
            </Field>
          )}
          <Field label="Interpreter">
            <Select<Settings['interpreter']>
              value={settings.interpreter}
              options={[
                { value: 'off', label: 'off (agent reads transcript)' },
                { value: 'rules', label: 'rules (deterministic)' },
                { value: 'llm', label: `LLM (${settings.offers?.llm ?? 'local'})` },
                { value: 'hybrid', label: `rules + LLM (${settings.offers?.llm ?? 'local'})` },
                { value: 'claude', label: 'one Claude Code agent (your settings)' },
              ]}
              onChange={(interpreter) => api.settings({ ...settings, interpreter }).catch(report)}
            />
          </Field>
          <Checkbox label="Auto-apply" checked={settings.autoApply} onChange={(autoApply) => api.settings({ ...settings, autoApply }).catch(report)} />
        </Collapsible.Content>
      )}

      <div className="section-title">Conversation</div>
      <div className="transcript" ref={logRef}>
        {transcript.length === 0 && <div className="empty-hint">Join with a microphone, or type below. Try “add a queue called order events in speculos”.</div>}
        {transcript.length > shown && (
          <button className="btn earlier" onClick={() => setShown((n) => n + 30)}>
            Show {Math.min(30, transcript.length - shown)} earlier
          </button>
        )}
        {transcript.slice(-shown).map((s) => (
          <div key={s.id} className={`seg${s.source.startsWith('agent:') ? ' agent' : s.source === 'speculos' ? ' speculos' : ''}`}>
            {naming?.seg === s.id ? (
              <input
                className="speaker-name"
                autoFocus
                value={naming.name}
                aria-label="Name of this speaker"
                onChange={(e) => setNaming({ seg: s.id, name: e.target.value })}
                onBlur={() => setNaming(null)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') setNaming(null);
                  if (e.key === 'Enter' && s.speakerId) {
                    api.nameSpeaker(s.source, s.speakerId, naming.name);
                    setNaming(null);
                  }
                }}
              />
            ) : s.speakerId ? (
              <button className="speaker" style={{ color: speakerColor(s.speaker) }} title="Rename this speaker" onClick={() => setNaming({ seg: s.id, name: s.speaker })}>
                {s.speaker}
              </button>
            ) : (
              <span className="speaker" style={{ color: speakerColor(s.speaker) }}>{s.speaker}</span>
            )}
            <span>{highlight(s.text, lex)}</span>
          </div>
        ))}
      </div>
      {busy.length > 0 && (
        <div className="answering" aria-live="polite">
          {busy.map((b) => (
            <div key={b}>
              <span className="dots" aria-hidden="true">
                <i />
                <i />
                <i />
              </span>{' '}
              {b}
            </div>
          ))}
        </div>
      )}
      <div className="say">
        <input placeholder="Say something (typed)…" value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && send()} />
        <button className="btn" onClick={send}>Send</button>
      </div>

      {pending.length > 0 && (
        // Folded cards show one line; the whole list folds too.
        <Collapsible.Root defaultOpen>
          <Collapsible.Trigger className="section-title fold">
            <Caret /> Suggestions ({pending.length})
          </Collapsible.Trigger>
          <Collapsible.Content className="suggestions">
            {pending.map((s) => (
              <Collapsible.Root key={s.id} className={`suggestion ${s.status}`}>
                <Collapsible.Trigger className="sg-head">
                  <Caret />
                  <span className="sg-line">{s.decision ? `Decision: ${s.decision.title}` : s.summary[0]}{!s.decision && s.summary.length > 1 ? ` (+${s.summary.length - 1})` : ''}</span>
                  <span className="sg-src">{s.source.replace('agent:', '')}</span>
                </Collapsible.Trigger>
                <Collapsible.Content>
                  <div className="sg-quote">
                    <span className="speaker" style={{ color: speakerColor(s.speaker) }}>{s.speaker}</span> “{s.text}”
                  </div>
                  {s.summary.map((l, i) => (
                    <div key={i} className="sg-op">{l}</div>
                  ))}
                </Collapsible.Content>
                {s.error && <div className="sg-error">{s.error}</div>}
                <div className="sg-actions">
                  <button className="btn small primary" onClick={() => api.decide(s.id, true).catch(report)}>Apply</button>
                  <button className="btn small" onClick={() => api.decide(s.id, false).catch(report)}>Dismiss</button>
                </div>
              </Collapsible.Root>
            ))}
          </Collapsible.Content>
        </Collapsible.Root>
      )}
    </Collapsible.Root>
  );
}
