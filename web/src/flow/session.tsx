// The session of an opened feature. Centre: a one-line "next up" from the
// moderator, the conversation, and typing or talking. Right: exactly where it
// is, who is in, and the gate. Everything else is one click away.
import { useEffect, useMemo, useRef, useState } from 'react';
import { api, report, setRoomFeature } from '../api';
import { voice, type Speaking } from '../tts';
import type { AgentInfo, Feature, Level, ModeratorStyle, Segment } from '../types';
import { TRACK_LEVELS } from '../types';
import { startVoice, type VoiceSession } from '../voice';
import { ARCH_FLOORS, ArchPanel } from './arch';
import { RolesList } from './roles';
import { DecisionDetail, DiffSheet } from './edit';
import { AgentFace, Face, Icon, Lamps, ModFace, Ring } from './faces';
import type { Live } from './FlowApp';
import { GateSheet, SendBackBar } from './gate';
import { Md } from './md';
import { drLabel, eur, FLOOR_NAME, isPrep, PREP_ID, scrubNames, shownName, floorInfo, floorsOf, gateOf, isAdr, isC4View, needOf, kindOf, lampsOf, MODERATORS, modImg, myName, num, peopleIn, styleOf, viewForFloor, whyLine } from './util';


export function Session({ f, live, at, onClose }: { f: Feature; live: Live; at?: Level; onClose: () => void }) {
  const floors = floorsOf(live.settings);
  // Every open feature has its own room; this page is it.
  const isRoom = f.status === 'open';
  const level: Level = (at && floors.includes(at) ? at : null) || f.level;
  useEffect(() => {
    setRoomFeature(f.number);
    return () => setRoomFeature(null);
  }, [f.number]);
  const fl = floorInfo(f, level);
  const [gate, setGate] = useState(false);
  const [arch, setArch] = useState(() => ARCH_FLOORS.includes(level));
  const [big, setBig] = useState(false);
  useEffect(() => {
    setArch(ARCH_FLOORS.includes(level));
    setBig(false);
  }, [level, f.number]);
  useEffect(() => {
    if (!big) return;
    const esc = (e: KeyboardEvent) => e.key === 'Escape' && setBig(false);
    window.addEventListener('keydown', esc);
    return () => window.removeEventListener('keydown', esc);
  }, [big]);
  const [diff, setDiff] = useState(false);
  const style = styleOf(live.settings);
  const me = myName();
  const myInvite = (f.invites ?? []).find((i) => i.person === me && !i.cat);

  return (
    <div className="fw-session">
      <div className="fw-bighead">
        <h3>
          <span className="fw-muted">{num(f.number)}</span> {f.title}
        </h3>
        {f.spend && (
          <a className="fw-sofar" href={`#/f/${f.number}/monitor`} title={`people ${eur(f.spend.people)} · agents ${eur(f.spend.agents, f.spend.estimated)}`}>
            {eur(f.spend.total, f.spend.estimated)} so far
          </a>
        )}
        <span className="fw-sp" />
        <button className="fw-quietlink" onClick={() => setDiff(true)}>
          Diff
        </button>
        <a className="fw-quietlink" href={`#/f/${f.number}/details`}>
          Details
        </a>
        <button className="fw-iconbtn" onClick={onClose} title="Back to all features" aria-label="Close">
          <Icon name="close" />
        </button>
      </div>
      <div className="fw-bigbody">
        {f.sendBack && <SendBackBar f={f} floors={floors} style={style} />}
        {myInvite && (
          <div className="fw-banner inv">
            <ModFace style={style} small />
            <span className="fw-sp">
              <b>The moderator asks for you.</b> {myInvite.why}
            </span>
            <button className="fw-btn" onClick={() => api.act({ do: 'invite', person: me, why: myInvite.why, cat: true }).catch(report)}>
              Send your cat
            </button>
            <button className="fw-btn fw-primary" onClick={() => api.act({ do: 'participants', add: [me] }).catch(report)}>
              Join
            </button>
          </div>
        )}
        <div className="fw-sgrid">
          <section className="fw-mid">
            <NextUp f={f} level={level} live={live} style={style} arch={arch} onArch={() => setArch(!arch)} />
            <OpenDecisions f={f} level={level} live={live} />
            <Recommendations f={f} level={level} live={live} />
            {arch && !big && <ArchPanel live={live} feature={f.number} start={isRoom && isC4View(live.sharedView) ? live.sharedView! : viewForFloor(level, live.model)} onExpand={() => setBig(true)} onHide={() => setArch(false)} />}
            <DecisionsCard f={f} live={live} />
            <ArtifactsCard f={f} level={level} live={live} />
          </section>
          <aside className="fw-right">
            <div className="fw-sidechat">
              <div className="fw-label">Conversation</div>
              <Conversation live={live} f={f} style={style} level={level} />
              <Composer live={live} disabled={!isRoom && f.status === 'open'} />
            </div>
            <Where f={f} level={level} floors={floors} />
            <GateCard f={f} level={level} floors={floors} isRoom={isRoom} onOpen={() => setGate(true)} />
            <WhoCard f={f} level={level} me={me} live={live} />
            <RulesShield f={f} live={live} />
          </aside>
        </div>
      </div>
      {big && (
        <div className="fw-archfocus">
          <ArchPanel live={live} feature={f.number} start={isRoom && isC4View(live.sharedView) ? live.sharedView! : viewForFloor(level, live.model)} expanded onExpand={() => setBig(false)} onHide={() => setBig(false)} />
          <aside className="fw-archside">
            <div className="fw-label">Conversation</div>
            <Conversation live={live} f={f} style={style} level={level} />
            <Composer live={live} disabled={!isRoom && f.status === 'open'} />
          </aside>
        </div>
      )}
      {gate && fl && <GateSheet f={f} fl={fl} floors={floors} isRoom={isRoom} onClose={() => setGate(false)} onDiff={() => (setGate(false), setDiff(true))} />}
      {diff && <DiffSheet f={f} level={level} floors={floors} model={live.model} decisions={live.decisions} onClose={() => setDiff(false)} />}
    </div>
  );
}

// ---------------------------------------------------------------------------
// The moderator: one line, the rest on click
// ---------------------------------------------------------------------------

function NextUp({ f, level, live, style, arch, onArch }: { f: Feature; level: Level; live: Live; style: ModeratorStyle; arch: boolean; onArch: () => void }) {
  const agenda = floorInfo(f, level)?.agenda ?? [];
  const open = agenda.filter((a) => !a.done);
  const [showAgenda, setShowAgenda] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const next = open[0];
  const focus = floorInfo(f, level)?.focus;
  const lastSaid = [...live.transcript].reverse().find((t) => t.source === 'agent:moderator' && t.feature === f.number)?.text;
  const topic = focus?.topic || next?.item || '';
  const summary = focus?.summary || '';
  return (
    <div className="fw-nextup fw-modcard">
      <div className="fw-modtop">
        <ModFace style={style} />
        <div className="fw-xx">
          <div className="fw-label">Now discussing</div>
          <div className="fw-topic">{topic || 'Nothing yet. The moderator picks a topic once people talk.'}</div>
          {summary ? <p className="fw-summary">{summary}</p> : lastSaid ? <p className="fw-summary fw-muted">Moderator: {lastSaid}</p> : null}
        </div>
      </div>
      <div className="fw-nextrow">
        <button className="fw-nexttext" onClick={() => setShowAgenda(!showAgenda)} title="The moderator's agenda for this floor" aria-expanded={showAgenda}>
          {next ? (
            <>
              <span className="fw-muted">Next up</span> {next.item}
              {next.who && <span className="fw-accent"> · {next.who}</span>}
              {open.length > 1 && <span className="fw-muted"> · {open.length - 1} more</span>}
            </>
          ) : agenda.length ? (
            <span className="fw-muted">Agenda done on this floor</span>
          ) : (
            <span className="fw-muted">The moderator sets an agenda after the first pause</span>
          )}
        </button>
        <button className="fw-quietlink fw-inline" onClick={onArch}>
          <Icon name="layers" size={15} /> {arch ? 'Hide architecture' : 'Show architecture'}
        </button>
        <button className="fw-iconbtn" onClick={() => setShowSettings(!showSettings)} title="Moderator style and voices" aria-label="Moderator settings" aria-expanded={showSettings}>
          <Icon name="gear" />
        </button>
      </div>
      {showAgenda && agenda.length > 0 && (
        <ol className="fw-agenda">
          {agenda.map((a, k) => (
            <li key={`${k}${a.item}`} className={a.done ? 'done' : ''}>
              <span>{a.item}</span>
              {a.who && <span className="fw-muted">{a.who}</span>}
            </li>
          ))}
        </ol>
      )}
      {showSettings && <ModeratorSettings live={live} style={style} />}
    </div>
  );
}

function ModeratorSettings({ live, style }: { live: Live; style: ModeratorStyle }) {
  const settings = live.settings;
  const m = MODERATORS.find((x) => x.id === style)!;
  if (!settings) return null;
  const setStyle = (s: ModeratorStyle) => api.settings({ ...settings, moderator: { voice: false, voiceId: '', ...settings.moderator, style: s } }).catch(report);
  return (
    <div className="fw-settings">
      <div className="fw-label">Directness · {m.name}</div>
      <div className="fw-slider" role="radiogroup" aria-label="Moderator directness">
        <div className="fw-track" />
        {MODERATORS.map((x, i) => (
          <button
            key={x.id}
            role="radio"
            aria-checked={x.id === style}
            className={`fw-stop${x.id === style ? ' cur' : ''}${i === 3 ? ' off' : ''}`}
            style={{ left: `${[6, 35, 64, 93][i]}%` }}
            title={`${x.name} · ${x.label}: ${x.blurb}`}
            onClick={() => setStyle(x.id)}
          >
            <img src={modImg(x.id)} alt="" />
            <span>{x.name}</span>
          </button>
        ))}
      </div>
      <div className="fw-ends">
        <span>Vlaming</span>
        <span>Hollander</span>
      </div>
      <div className="fw-muted">{m.blurb}</div>
      <div className="fw-toggles">
        {settings.offers?.tts && (
          <label className="fw-toggle" title="The moderator speaks out loud for everyone (ElevenLabs)">
            <input
              type="checkbox"
              checked={settings.moderator?.voice ?? false}
              onChange={(e) => api.settings({ ...settings, moderator: { style: 'wim', voiceId: '', ...settings.moderator, voice: e.target.checked } }).catch(report)}
            />
            Moderator speaks
          </label>
        )}
        <label className="fw-toggle" title="Every agent speaks its turns out loud, each with its own voice; text is always shown">
          <input type="checkbox" checked={settings.voice?.agents ?? false} onChange={(e) => api.settings({ ...settings, voice: { ...settings.voice, agents: e.target.checked } }).catch(report)} />
          All agents speak
        </label>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The conversation
// ---------------------------------------------------------------------------

/** One step of the moderator's turn, in plain words. */
function stepLine(s: Segment, full = false): string {
  const t = s.tool!;
  if (t.reasoning) return full ? s.text : `Thinking: ${s.text.replace(/\s+/g, ' ').slice(0, 140)}${s.text.length > 140 ? '…' : ''}`;
  const name = (t.name ?? 'tool').replace(/^mcp__speculos__/, '');
  const input = t.input && typeof t.input === 'object' ? JSON.stringify(t.input) : '';
  return `Uses ${name}${input && input !== '{}' ? `: ${input.slice(0, full ? 400 : 120)}` : ''}`;
}

function Conversation({ live, f, style, level }: { live: Live; f: Feature; style: ModeratorStyle; level: Level }) {
  // This feature's room only: what was said about other features stays in their rooms.
  const mine = useMemo(() => live.transcript.filter((s) => s.feature === f.number), [live.transcript, f.number]);
  const thinking = live.thinkingIn.includes(f.number);
  const segs = useMemo(() => mine.filter((s) => kindOf(s) !== 'tool' && s.text.trim()).slice(-80), [mine]);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const b = box.current;
    if (b) b.scrollTop = b.scrollHeight;
  }, [segs.length]);
  // The moderator's reasoning and tool calls since the last thing said: what it is doing now.
  const steps = useMemo(() => {
    const t = mine;
    let i = t.length;
    while (i > 0 && t[i - 1].tool) i--;
    return t.slice(i);
  }, [mine]);
  const running = live.agents.filter((a) => a.run.status === 'running' && a.agent.id !== 'moderator' && (a.run.feature ?? f.number) === f.number);
  const preparing = running.some((a) => a.agent.id === PREP_ID);
  const busy = running.filter((a) => a.agent.id !== PREP_ID);
  return (
    <div className="fw-card fw-talk" ref={box}>
      {segs.length === 0 && <div className="fw-muted">Nobody has spoken yet. Type below, or press the microphone and talk.</div>}
      {segs.map((s) => (
        <Turn key={s.id} s={s} style={style} />
      ))}
      {preparing && (
        <div className="fw-event">
          <span className="fw-dots">
            <i />
            <i />
            <i />
          </span>
          Moderator is preparing the {FLOOR_NAME[level]} floor…
        </div>
      )}
      {(busy.length > 0 || (thinking && !preparing)) && (
        <div className="fw-event">
          <span className="fw-dots">
            <i />
            <i />
            <i />
          </span>
          {[...(thinking ? ['Moderator'] : []), ...busy.map((b) => shownName(b.agent.name))].join(', ')} {busy.length + (thinking ? 1 : 0) > 1 ? 'are' : 'is'} thinking
        </div>
      )}
      {thinking && steps.length > 0 && (
        <details className="fw-steps">
          <summary>{stepLine(steps.at(-1)!)}</summary>
          <ol>
            {steps.map((t) => (
              <li key={t.id}>{stepLine(t, true)}</li>
            ))}
          </ol>
        </details>
      )}
      <BuildLog agents={live.agents} feature={f.number} />
    </div>
  );
}

/** What the Implementer does, step by step, in the room of the feature it builds. */
export function BuildLog({ agents, feature }: { agents: AgentInfo[]; feature: number }) {
  const run = agents.find((a) => a.agent.id === 'implementer')?.run;
  if (!run?.log.length || run.feature !== feature) return null;
  const p = run.progress;
  return (
    <details className="fw-steps">
      <summary>
        Implementer{p ? ` ${p.done}/${p.parts.length}` : ''}: {run.log.at(-1)}
      </summary>
      <ol>
        {run.log.map((l, i) => (
          <li key={i}>{l}</li>
        ))}
      </ol>
    </details>
  );
}

function Turn({ s, style }: { s: Segment; style: ModeratorStyle }) {
  const k = kindOf(s);
  const at = new Date(s.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (k === 'sys')
    return (
      <div className="fw-event">
        <Icon name="right" size={14} />
        <span>{scrubNames(s.text.replace(/\*\*/g, ''))}</span>
        <span className="fw-time">{at}</span>
      </div>
    );
  const me = myName();
  const who =
    k === 'mod' ? (
      <ModFace style={style} small />
    ) : k === 'agent' ? (
      <AgentFace name={s.speaker} small />
    ) : (
      <Face name={s.speaker} small me={s.speaker === me} />
    );
  const name = k === 'mod' ? `Moderator · ${MODERATORS.find((m) => m.id === style)?.name}` : s.speaker === me ? `${s.speaker} (you)` : s.speaker;
  return (
    <div className={`fw-msg ${k}`}>
      {who}
      <div className="b">
        <div className="fw-msghead">
          <span className={k === 'person' ? '' : 'fw-accent'}>{name}</span>
          {k === 'agent' && <span className="fw-muted">agent</span>}
          {isPrep(s) && <span className="fw-muted">preparing the floor</span>}
          <span className="fw-time">{at}</span>
        </div>
        <Md text={k === 'person' ? s.text : scrubNames(s.text)} />
        {k === 'person' && s.speakerId && /^(Speaker\b|Unknown|speaker_)/i.test(s.speaker) && <NameSpeaker s={s} />}
      </div>
    </div>
  );
}

/** Room mic: Scribe tells voices apart; a person says whose voice it is. */
function NameSpeaker({ s }: { s: Segment }) {
  const [open, setOpen] = useState(false);
  const [v, setV] = useState('');
  if (!open)
    return (
      <button className="fw-link fw-whois" onClick={() => setOpen(true)}>
        Who is this?
      </button>
    );
  return (
    <form
      className="fw-fill"
      onSubmit={(e) => {
        e.preventDefault();
        if (v.trim()) api.nameSpeaker(s.source, s.speakerId!, v.trim()).then(() => setOpen(false), report);
      }}
    >
      <input className="fw-input" autoFocus placeholder="Their name" value={v} onChange={(e) => setV(e.target.value)} />
      <button className="fw-btn fw-primary" disabled={!v.trim()}>
        Save
      </button>
      <button type="button" className="fw-quietlink" onClick={() => setOpen(false)}>
        Cancel
      </button>
    </form>
  );
}

function Composer({ live, disabled }: { live: Live; disabled: boolean }) {
  const [name, setName] = useState(myName);
  const [draft, setDraft] = useState('');
  const [nameDraft, setNameDraft] = useState('');
  const [mic, setMic] = useState<'off' | 'connecting' | 'live'>('off');
  const [micMode, setMicMode] = useState<'personal' | 'room'>(() => (localStorage.getItem('flow.micMode') === 'room' ? 'room' : 'personal'));
  const pickMode = (m: 'personal' | 'room') => {
    localStorage.setItem('flow.micMode', m);
    setMicMode(m);
  };
  const [micNote, setMicNote] = useState<string | null>(null);
  const [level, setLevel] = useState(0);
  const session = useRef<VoiceSession | null>(null);
  const [speaking, setSpeaking] = useState<Speaking | null>(null);
  const [muted, setMuted] = useState(voice.muted);
  useEffect(() => voice.subscribe((s) => (setSpeaking(s), setMuted(voice.muted))), []);
  useEffect(() => () => session.current?.stop(), []);
  const settings = live.settings;
  const voiceOn = settings?.moderator?.voice ?? false;

  if (!name)
    return (
      <form
        className="fw-composer"
        onSubmit={(e) => {
          e.preventDefault();
          const n = nameDraft.trim();
          if (!n) return;
          localStorage.setItem('speculos.name', n);
          setName(n);
        }}
      >
        <input className="fw-input" placeholder="Your name, so the room knows who speaks" value={nameDraft} onChange={(e) => setNameDraft(e.target.value)} />
        <button className="fw-btn fw-primary" disabled={!nameDraft.trim()}>
          Join the room
        </button>
      </form>
    );

  const send = () => {
    const t = draft.trim();
    if (!t) return;
    setDraft('');
    api.say(t, name).catch(report);
  };
  const toggleMic = async () => {
    if (session.current) {
      session.current.stop();
      session.current = null;
      setMic('off');
      setLevel(0);
      return;
    }
    if (!settings) return;
    setMicNote(null);
    try {
      session.current = await startVoice(settings.voiceUrl, micMode === 'room' ? 'Room' : name, micMode, {
        onLevel: setLevel,
        onStatus: (s, d) => {
          if (s === 'live') setMic('live');
          else if (s === 'connecting') setMic('connecting');
          else {
            if (s === 'error') setMicNote(settings.offers?.scribeVoiceUrl || settings.voiceUrl.includes('/api/voice') ? (d ?? 'voice failed') : 'No voice service: start the server with ELEVENLABS_API_KEY.');
            session.current?.stop();
            session.current = null;
            setMic('off');
          }
        },
        onMessage: (m) => m.type === 'error' && setMicNote(String(m.error)),
      });
    } catch (e) {
      setMicNote(e instanceof Error ? e.message : String(e));
      setMic('off');
    }
  };
  return (
    <div className="fw-composerwrap">
      {speaking && (
        <div className="fw-caption" aria-live="polite">
          <ModFace style={styleOf(settings)} small />
          <span className="fw-sp">“{speaking.text}”</span>
          <button className="fw-link" onClick={() => voice.stop()}>
            Stop
          </button>
        </div>
      )}
      <form
        className="fw-composer"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <button
          type="button"
          className={`fw-mic ${mic}`}
          onClick={toggleMic}
          disabled={disabled}
          title={mic === 'off' ? 'Talk: your microphone is you' : 'Stop the microphone'}
          aria-label={mic === 'off' ? 'Start talking' : 'Stop talking'}
        >
          <span className="fw-meter" style={{ transform: `scale(${1 + Math.min(1, level * 10) * 0.5})` }} />
          <Icon name={mic === 'live' ? 'stop' : 'mic'} size={18} />
        </button>
        <input
          className="fw-input"
          disabled={disabled}
          placeholder={mic === 'live' ? (micMode === 'room' ? 'Listening to the room… or type' : `Listening, ${name}… or type`) : `Say something as ${name}…`}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
        />
        <button className="fw-btn fw-primary" disabled={disabled || !draft.trim()}>
          Send
        </button>
      </form>
      <div className="fw-composerfoot">
        <div className="fw-seg fw-micmode" role="radiogroup" aria-label="Microphone">
          <button type="button" role="radio" aria-checked={micMode === 'personal'} className={micMode === 'personal' ? 'cur' : ''} disabled={mic !== 'off'} onClick={() => pickMode('personal')} title="This microphone is you">
            Just me
          </button>
          <button type="button" role="radio" aria-checked={micMode === 'room'} className={micMode === 'room' ? 'cur' : ''} disabled={mic !== 'off'} onClick={() => pickMode('room')} title="One microphone for the room: voices are told apart (Scribe diarization); name them in the conversation">
            Room mic
          </button>
        </div>
        {micNote ? <span className="fw-bad">{micNote}</span> : mic === 'connecting' ? <span>connecting the microphone…</span> : null}
        <span className="fw-sp" />
        {voiceOn && (
          <button className="fw-link" onClick={() => voice.setMuted(!muted)}>
            {muted ? 'unmute here' : 'mute here'}
          </button>
        )}
        <button
          className="fw-link fw-quietlink"
          onClick={() => {
            localStorage.removeItem('speculos.name');
            setName('');
          }}
          title="Speak as someone else"
        >
          not {name}?
        </button>
      </div>
    </div>
  );
}


// ---------------------------------------------------------------------------
// The right pane: where, who, gate
// ---------------------------------------------------------------------------

function Where({ f, level, floors }: { f: Feature; level: Level; floors: Level[] }) {
  const why = whyLine(f);
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">Where</div>
      <div className="fw-where">
        <span className="fw-wherename">{f.status === 'done' ? 'Done' : FLOOR_NAME[level]}</span>
        <Lamps lamps={lampsOf(f, floors)} floors={floors} />
      </div>
      <div className="fw-floorsteps">
        {floors.map((l, i) => (
          <span key={l} className={l === level ? 'cur' : floors.indexOf(level) > i ? 'done' : ''}>
            {FLOOR_NAME[l]}
          </span>
        ))}
      </div>
      <div className={why.waits ? 'fw-warntext' : 'fw-muted'}>{why.text.replace(`${FLOOR_NAME[f.level]} · `, '')}</div>
    </div>
  );
}

function WhoCard({ f, level, me, live }: { f: Feature; level: Level; me: string; live: Live }) {
  const ppl = peopleIn(f, level);
  const [pick, setPick] = useState<string | null>(null);
  const SAYS = { in: 'in', invited: 'invited', cat: 'sent the cat', not: 'not needed' } as const;
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">Who</div>
      {ppl.length === 0 ? (
        <div className="fw-muted">Agents only. The moderator invites people when a question needs them.</div>
      ) : (
        <div className="fw-faces">
          {ppl.map((p) => (
            <button key={p.name} className={`fw-facebtn${pick === p.name ? ' cur' : ''}`} onClick={() => setPick(pick === p.name ? null : p.name)}>
              <Face name={p.name} state={p.state} me={p.name === me} />
              <span className={p.state === 'not' ? 'fw-muted' : ''}>{p.name}</span>
              <small className={`fw-state ${p.state}`}>{SAYS[p.state]}</small>
            </button>
          ))}
        </div>
      )}
      {pick &&
        (() => {
          const p = ppl.find((x) => x.name === pick);
          if (!p) return null;
          return (
            <div className="fw-pickrow">
              {p.why && <div className="fw-muted">{p.why}</div>}
              {p.state === 'invited' && (
                <div className="fw-pacts">
                  <button className="fw-btn" onClick={() => api.act({ do: 'invite', person: p.name, why: p.why, cat: true }).catch(report)}>
                    Send {p.name === me ? 'your' : 'their'} cat
                  </button>
                  <button className="fw-btn fw-primary" onClick={() => api.act({ do: 'participants', add: [p.name] }).catch(report)}>
                    Join
                  </button>
                </div>
              )}
              {p.state === 'cat' && (
                <button className="fw-btn" onClick={() => api.act({ do: 'participants', add: [p.name] }).catch(report)}>
                  Join in person
                </button>
              )}
            </div>
          );
        })()}
      <div className="fw-sublabel">Roles on the {FLOOR_NAME[level]} floor</div>
      <RolesList f={f} level={level} live={live} editable={f.status === 'open'} />
    </div>
  );
}

function GateCard({ f, level, floors, isRoom, onOpen }: { f: Feature; level: Level; floors: Level[]; isRoom: boolean; onOpen: () => void }) {
  const g = gateOf(f, level);
  const next = floors[floors.indexOf(level) + 1];
  const [showDone, setShowDone] = useState(false);
  if (f.status === 'done' || !g.of) return null;
  const done = floorInfo(f, level)?.gate.filter((x) => x.ok) ?? [];
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">{next ? `To move on to ${FLOOR_NAME[next]}` : 'To complete the feature'}</div>
      <div className="fw-gaterow">
        <Ring ok={g.ok} of={g.of} />
        <div className="fw-xx">
          {g.green ? <b className="fw-oktext">{next ? 'Ready to ride down' : 'Ready to complete'}</b> : <b>{g.missing.length} left</b>}
          <div className="fw-muted">{g.green ? (next ? 'Approve to send the spec down' : 'The last floor: approve to complete the feature') : `${g.ok} done`}</div>
        </div>
      </div>
      {g.missing.length > 0 && (
        <ul className="fw-needs">
          {g.missing.map((m) => (
            <NeedItem key={m.what} f={f} what={m.what} needed={m.needed} level={level} disabled={!isRoom} />
          ))}
        </ul>
      )}
      {done.length > 0 && (
        <button className="fw-quietlink fw-donetoggle" onClick={() => setShowDone(!showDone)}>
          {showDone ? 'Hide' : 'Show'} {done.length} done
        </button>
      )}
      {showDone && (
        <ul className="fw-needs done">
          {done.map((d) => (
            <li key={d.what}>
              <Icon name="check" size={15} className="fw-oktext" /> {needOf(d.what).text.split(':')[0]}
            </li>
          ))}
        </ul>
      )}
      <div className="fw-gateacts">
        {g.green ? (
          <button className="fw-btn fw-primary" onClick={onOpen} disabled={!isRoom}>
            {next ? `Ride down to ${FLOOR_NAME[next]}` : 'Complete the feature'}
          </button>
        ) : (
          <button className="fw-quietlink" onClick={onOpen}>
            Checklist and override
          </button>
        )}
      </div>
    </div>
  );
}

function NeedItem({ f, what, needed, level, disabled }: { f: Feature; what: string; needed?: string; level: Level; disabled: boolean }) {
  const need = needOf(what);
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState('');
  const [label, derived] = need.text.split(': ');
  const help = needed ?? derived;
  const submit = () => {
    const t = v.trim();
    if (!t || !need.fill) return;
    const act =
      need.fill.kind === 'role' ? { do: 'crew', feature: f.number, level, role: need.fill.role, who: t } : { do: 'spec', feature: f.number, level, section: need.fill.section, add: t };
    api.act(act).then(() => (setEditing(false), setV('')), report);
  };
  return (
    <li>
      <span className="fw-needdot" />
      <div className="fw-xx">
        <div>{label}</div>
        {help && <div className="fw-muted">{help}</div>}
        {editing ? (
          <form
            className="fw-fill"
            onSubmit={(e) => {
              e.preventDefault();
              submit();
            }}
          >
            <input className="fw-input" autoFocus value={v} onChange={(e) => setV(e.target.value)} placeholder={need.fill?.kind === 'role' ? 'A name, e.g. Sofie' : 'One line'} />
            <button className="fw-btn fw-primary" disabled={!v.trim()}>
              Save
            </button>
          </form>
        ) : (
          need.fill &&
          !disabled && (
            <button className="fw-link" onClick={() => (setEditing(true), setV(need.fill?.kind === 'role' ? myName() : ''))}>
              Fill in
            </button>
          )
        )}
      </div>
    </li>
  );
}

/** The artifacts of this feature's track on this floor: screenshots, videos, ERD and code diffs, by C4 node. */
/** A screenshot, video or GIF where the browser can show it; else its path. */
function Media({ kind, source, title }: { kind: string; source: string; title: string }) {
  const shown = /^(https?:|\/|data:)/.test(source);
  if (shown && (kind === 'video' || /\.(mp4|webm|mov)$/i.test(source))) return <video className="fw-media" src={source} controls muted loop playsInline />;
  if (shown && (['screenshot', 'gif'].includes(kind) || /\.(png|jpe?g|gif|webp|svg)$/i.test(source))) return <img className="fw-media" src={source} alt={title} />;
  return <code className="fw-small" style={{ wordBreak: 'break-all' }}>{source}</code>;
}

/** The floor's artifacts: what the moderator proposes to make (screenshots, videos, GIFs), and what was made. */
function ArtifactsCard({ f, level, live }: { f: Feature; level: Level; live: Live }) {
  const t = live.tracks.find((t) => t.feature === f.number);
  const proposed = floorInfo(f, level)?.focus?.artifacts ?? [];
  const arts = t && (TRACK_LEVELS as string[]).includes(level) ? t.artifacts.filter((a) => a.level === level) : [];
  const [adding, setAdding] = useState<number | null>(null);
  const [src, setSrc] = useState('');
  const name = (id: string) => live.model?.elements.find((e) => e.id === id)?.name ?? id;
  const attach = (i: number) =>
    api
      .act({ do: 'focus', level, artifacts: proposed.map((a, k) => (k === i ? { ...a, source: src.trim() } : a)) })
      .then(() => (setAdding(null), setSrc('')), report);
  if (!proposed.length && !arts.length && !t) return null;
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">Artifacts</div>
      {!proposed.length && !arts.length && <p className="fw-muted">None on this floor yet. The moderator proposes screenshots, videos or GIFs that show the change.</p>}
      <ul className="fw-decs">
        {proposed.map((a, i) => (
          <li key={`p${i}`}>
            <span className="fw-drlabel">{a.kind}</span>
            <div className="fw-xx">
              <b>{a.title}</b>
              <div className="fw-muted fw-small">
                {a.source ? 'made' : 'proposed by the moderator'}
                {a.node ? ` · on ${name(a.node)}` : ''}
                {a.why ? ` · ${a.why}` : ''}
              </div>
              {a.source ? (
                <Media kind={a.kind} source={a.source} title={a.title} />
              ) : adding === i ? (
                <form
                  className="fw-fill"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (src.trim()) attach(i);
                  }}
                >
                  <input className="fw-input" autoFocus placeholder="A link, or a file in the repository" value={src} onChange={(e) => setSrc(e.target.value)} />
                  <button className="fw-btn fw-primary">Add</button>
                </form>
              ) : (
                <button className="fw-btn fw-small" onClick={() => (setAdding(i), setSrc(''))}>
                  Add the {a.kind}
                </button>
              )}
            </div>
          </li>
        ))}
        {[...arts].reverse().map((a) => (
          <li key={a.number}>
            <span className="fw-drlabel">{a.kind.replace('-', ' ')}</span>
            <div className="fw-xx">
              <b>{a.title}</b>
              <div className="fw-muted fw-small">
                on {name(a.node)} · {a.by}
                {a.unblocks ? ` · for DR-${a.unblocks}` : ''}
              </div>
              <Media kind={a.kind} source={a.source} title={a.title} />
            </div>
          </li>
        ))}
      </ul>
      {t && (TRACK_LEVELS as string[]).includes(level) && (
        <a className="fw-link" href={`#/room/${t.number}/${level}`}>
          Open in the room
        </a>
      )}
    </div>
  );
}

/** Decisions still to make on this feature: the first thing the room should see. */
function OpenDecisions({ f, level, live }: { f: Feature; level: Level; live: Live }) {
  const [open, setOpen] = useState<number | null>(null);
  const ds = live.decisions.filter((d) => d.feature === f.number && d.status === 'proposed');
  const waiting = live.suggestions.filter((x) => x.status === 'pending' && x.decision);
  const openD = live.decisions.find((d) => d.number === open);
  const set = (n: number, status: 'accepted' | 'rejected') => api.editDecision(n, { status }).catch(report);
  const count = ds.length + waiting.length;
  return (
    <div className="fw-card fw-box fw-opendecs">
      <div className="fw-label">Open decisions{count ? ` · ${count}` : ''}</div>
      {!count && <p className="fw-muted">None open on the {FLOOR_NAME[level]} floor.</p>}
      <ul className="fw-decs">
        {waiting.map((x) => (
          <li key={`s${x.id}`}>
            <span className="fw-drlabel">new</span>
            <span className="fw-xx">{x.decision!.title}</span>
            <span className="fw-hintacts">
              <button className="fw-btn fw-primary fw-small" onClick={() => api.decide(x.id, true).catch(report)}>
                Accept
              </button>
              <button className="fw-quietlink fw-small" onClick={() => api.decide(x.id, false).catch(report)}>
                Reject
              </button>
            </span>
          </li>
        ))}
        {ds.map((d) => (
          <li key={d.number}>
            <span className="fw-drlabel">{drLabel(d)}</span>
            <button className="fw-plainbtn fw-xx" onClick={() => setOpen(d.number)}>
              {d.title}
            </button>
            <span className="fw-hintacts">
              <button className="fw-btn fw-primary fw-small" onClick={() => set(d.number, 'accepted')}>
                Accept
              </button>
              <button className="fw-quietlink fw-small" onClick={() => set(d.number, 'rejected')}>
                Reject
              </button>
            </span>
          </li>
        ))}
      </ul>
      {openD && <DecisionDetail d={openD} onClose={() => setOpen(null)} />}
    </div>
  );
}

/** What people, cats and agents recommend, as the moderator keeps it. */
function Recommendations({ f, level, live }: { f: Feature; level: Level; live: Live }) {
  const recs = floorInfo(f, level)?.focus?.recommendations ?? [];
  if (!recs.length) return null;
  const [made, setMade] = useState<Set<string>>(new Set());
  // A pending decision: it shows under Open decisions, where people accept or reject it.
  const propose = (r: { by: string; text: string }) =>
    fetch('/api/decisions', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ title: r.text, decision: r.text, context: `Recommended by ${shownName(r.by)}.`, speaker: myName() || 'Session' }),
    })
      .then((x) => (x.ok ? setMade((m) => new Set(m).add(r.text)) : x.json().then((j) => Promise.reject(new Error(j.error ?? x.statusText)))))
      .catch(report);
  const pending = new Set(live.suggestions.filter((x) => x.status === 'pending' && x.decision).map((x) => x.decision!.title));
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">Recommendations</div>
      <ul className="fw-recs">
        {recs.map((r, i) => (
          <li key={i}>
            <b>{shownName(r.by)}</b>
            <span className="fw-xx">{r.text}</span>
            {live.decisions.some((d) => d.feature === f.number && d.title === r.text) ? (
              <span className="fw-muted fw-small">Decided</span>
            ) : made.has(r.text) || pending.has(r.text) ? (
              <span className="fw-muted fw-small">Under open decisions</span>
            ) : (
              <button className="fw-btn fw-small" onClick={() => propose(r)} title="Put it under Open decisions, to accept or reject">
                Make it a decision
              </button>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function DecisionsCard({ f, live }: { f: Feature; live: Live }) {
  const [open, setOpen] = useState<number | null>(null);
  const openD = live.decisions.find((d) => d.number === open);
  const ds = live.decisions.filter((d) => d.feature === f.number && !['rejected', 'superseded', 'proposed'].includes(d.status));
  if (!ds.length) return null;
  const shown = ds.slice(-3).reverse();
  return (
    <div className="fw-card fw-box">
      <div className="fw-label">Decided</div>
      <ul className="fw-decs">
        {shown.map((d) => (
          <li key={d.number}>
            <span className={isAdr(d) ? 'fw-adrlabel' : 'fw-drlabel'}>{drLabel(d)}</span>
            <div className="fw-xx">
              <button className="fw-plainbtn" onClick={() => setOpen(d.number)}>
                {d.title}
              </button>
              {d.status === 'proposed' && <span className="fw-muted"> · proposed</span>}
              {!isAdr(d) && d.promoteSuggested && (
                <div className="fw-hint">
                  <span className="fw-muted">Moderator: {scrubNames(d.promoteSuggested)}{d.promoteSuggestedBy && shownName(d.promoteSuggestedBy) !== 'Moderator' ? ` (${d.promoteSuggestedBy})` : ''}. Promote?</span>
                  <span className="fw-hintacts">
                    <button className="fw-link" onClick={() => api.promote(d.number).catch(report)}>
                      Promote to ADR
                    </button>
                    <button className="fw-quietlink" onClick={() => api.demote(d.number).catch(report)}>
                      Keep as DR
                    </button>
                  </span>
                </div>
              )}
              {!isAdr(d) && !d.promoteSuggested && (
                <button className="fw-quietlink fw-small" onClick={() => api.promote(d.number).catch(report)}>
                  Promote to ADR
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {ds.length > 3 && (
        <a className="fw-link" href={`#/f/${f.number}/details`}>
          All {ds.length} decisions
        </a>
      )}
      {openD && <DecisionDetail d={openD} onClose={() => setOpen(null)} />}
    </div>
  );
}

function RulesShield({ f, live }: { f: Feature; live: Live }) {
  const rules = live.decisions.filter((d) => d.status === 'accepted' && isAdr(d));
  void f;
  const [open, setOpen] = useState(false);
  return (
    <div className="fw-shieldwrap">
      <button className="fw-shield" onClick={() => setOpen(!open)} aria-expanded={open} title="House rules (ADRs) the moderator applies">
        <Icon name="shield" size={18} />
        <span>House rules</span>
        <b>{rules.length}</b>
      </button>
      {open && (
        <div className="fw-card fw-popover">
          {rules.length === 0 && <div className="fw-muted">No house rules yet.</div>}
          {rules.slice(-5).reverse().map((d) => (
            <a key={d.number} className="fw-poprow" href={`#/rules/${d.number}`}>
              <span className="fw-muted">ADR-{d.number}</span> {d.title}
            </a>
          ))}
          <a className="fw-link" href="#/rules">
            All rules
          </a>
        </div>
      )}
    </div>
  );
}
