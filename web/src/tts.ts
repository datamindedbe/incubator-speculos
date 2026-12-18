// The moderator's voice. The server streams ElevenLabs audio over the room's
// WebSocket as raw PCM16 chunks ({type: 'tts', id, seq, rate, audio, text?},
// then {type: 'tts.end', id}); each chunk is scheduled with Web Audio right
// after the previous one, so playback starts on the first chunk.
//
// Barge-in: while the moderator speaks, the microphone (voice.ts) feeds its
// level to `hear`; ~200 ms of speech stops playback and the server is told.

export interface TtsChunk {
  type: 'tts';
  id: number;
  seq: number;
  rate: number;
  audio: string;
  text?: string;
}

export interface Speaking {
  id: number;
  text: string;
}

/** RMS above which a mic frame counts as someone speaking. */
const SPEECH_RMS = 0.03;
/** How long someone must speak before the moderator stops. */
const BARGE_IN_MS = 200;

class Voice {
  private ctx: AudioContext | null = null;
  private next = 0;
  private sources: AudioBufferSourceNode[] = [];
  /** The utterance playing, or the last one that was cut off (its chunks are dropped). */
  private current: Speaking | null = null;
  private dropped = new Set<number>();
  private speechMs = 0;
  private listeners = new Set<(s: Speaking | null) => void>();
  muted = localStorage.getItem('speculos.ttsMuted') === '1';
  /** Called when someone talks over the moderator. */
  onInterrupt: (id: number) => void = () => {};

  subscribe(f: (s: Speaking | null) => void): () => void {
    this.listeners.add(f);
    return () => this.listeners.delete(f);
  }

  /** True while audio is coming out of the speakers. */
  get playing(): boolean {
    return !!this.current && !!this.ctx && this.ctx.currentTime < this.next;
  }

  setMuted(m: boolean) {
    this.muted = m;
    localStorage.setItem('speculos.ttsMuted', m ? '1' : '0');
    if (m) this.stop();
    this.emit();
  }

  chunk(m: TtsChunk) {
    if (this.muted || this.dropped.has(m.id)) return;
    if (!this.ctx) this.ctx = new AudioContext();
    const ctx = this.ctx;
    if (ctx.state === 'suspended') void ctx.resume();
    if (this.current?.id !== m.id) {
      this.current = { id: m.id, text: m.text ?? '' };
      this.speechMs = 0;
      this.emit();
    } else if (m.text) {
      this.current = { id: m.id, text: m.text };
      this.emit();
    }
    const bytes = Uint8Array.from(atob(m.audio), (c) => c.charCodeAt(0));
    const pcm = new Int16Array(bytes.buffer, 0, bytes.length >> 1);
    if (!pcm.length) return;
    const buf = ctx.createBuffer(1, pcm.length, m.rate);
    const ch = buf.getChannelData(0);
    for (let i = 0; i < pcm.length; i++) ch[i] = pcm[i] / 0x8000;
    const src = ctx.createBufferSource();
    src.buffer = buf;
    src.connect(ctx.destination);
    // A small lead on the first chunk absorbs network jitter.
    const at = Math.max(this.next, ctx.currentTime + 0.05);
    src.start(at);
    this.next = at + buf.duration;
    src.onended = () => {
      this.sources = this.sources.filter((s) => s !== src);
      if (!this.sources.length) this.finish();
    };
    this.sources.push(src);
  }

  end(id: number) {
    this.dropped.delete(id);
    if (this.current?.id === id && !this.sources.length) this.finish();
  }

  /** Stop playing now; the rest of this utterance is dropped. */
  stop() {
    if (this.current) this.dropped.add(this.current.id);
    for (const s of this.sources) {
      s.onended = null;
      try {
        s.stop();
      } catch {
        /* not started yet */
      }
    }
    this.sources = [];
    this.next = 0;
    this.finish();
  }

  /**
   * One microphone frame's level. 'send': transcribe it; 'hold': the moderator
   * is speaking, so keep it back (its own voice must not be transcribed);
   * 'barge': someone talked over the moderator, who stopped: send the held
   * frames too, they hold the start of what was said.
   */
  hear(rms: number, frameMs: number): 'send' | 'hold' | 'barge' {
    if (!this.playing) {
      this.speechMs = 0;
      return 'send';
    }
    this.speechMs = rms > SPEECH_RMS ? this.speechMs + frameMs : 0;
    if (this.speechMs < BARGE_IN_MS) return 'hold';
    const id = this.current!.id;
    this.stop();
    this.onInterrupt(id);
    return 'barge';
  }

  private finish() {
    if (!this.current) return;
    this.current = null;
    this.emit();
  }

  private emit() {
    for (const f of this.listeners) f(this.current);
  }
}

export const voice = new Voice();
