import { getRoomFeature } from './api';
// Microphone capture: an AudioWorklet resamples to 16 kHz mono PCM16 and the
// chunks are streamed to the local voice service over a WebSocket. Several
// people can join from their own laptops at the same time; each connection is
// its own audio source, so overlapping speech is transcribed in parallel.

import { voice as moderatorVoice } from './tts';

export type VoiceMode = 'personal' | 'room';

export interface VoiceSession {
  stop: () => void;
}

export interface VoiceEvents {
  onLevel: (rms: number) => void;
  onStatus: (s: 'connecting' | 'live' | 'closed' | 'error', detail?: string) => void;
  onMessage?: (m: { type: string; [k: string]: unknown }) => void;
}

export async function startVoice(voiceUrl: string, name: string, mode: VoiceMode, ev: VoiceEvents): Promise<VoiceSession> {
  ev.onStatus('connecting');
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
  });
  const ctx = new AudioContext();
  await ctx.audioWorklet.addModule('/pcm-worklet.js');
  const src = ctx.createMediaStreamSource(stream);
  const node = new AudioWorkletNode(ctx, 'pcm16', { processorOptions: { targetRate: 16000 } });
  src.connect(node);

  const params = new URLSearchParams({ name, mode, source: `${name || 'browser'}@${navigator.platform || 'web'}` });
  // What is said goes to the room of the feature this page is on.
  const feature = getRoomFeature();
  if (feature != null) params.set('feature', String(feature));
  const ws = new WebSocket(`${voiceUrl.replace(/\/$/, '')}/listen?${params}`);
  ws.binaryType = 'arraybuffer';
  ws.onopen = () => ev.onStatus('live');
  ws.onerror = () => ev.onStatus('error', `cannot reach the voice service at ${voiceUrl}`);
  ws.onclose = () => ev.onStatus('closed');
  ws.onmessage = (m) => {
    if (typeof m.data === 'string') ev.onMessage?.(JSON.parse(m.data));
  };

  // While the moderator speaks, frames are held back, not transcribed; the
  // last few are kept so a barge-in keeps its first words.
  let held: ArrayBuffer[] = [];
  node.port.onmessage = (e: MessageEvent<{ pcm: ArrayBuffer; rms: number }>) => {
    ev.onLevel(e.data.rms);
    const what = moderatorVoice.hear(e.data.rms, (e.data.pcm.byteLength / 2 / 16000) * 1000);
    if (what === 'hold') {
      held = [...held.slice(-2), e.data.pcm];
      return;
    }
    const out = what === 'barge' ? [...held, e.data.pcm] : [e.data.pcm];
    held = [];
    if (ws.readyState === WebSocket.OPEN) out.forEach((pcm) => ws.send(pcm));
  };

  return {
    stop: () => {
      node.port.onmessage = null;
      src.disconnect();
      node.disconnect();
      stream.getTracks().forEach((t) => t.stop());
      ctx.close();
      ws.close();
    },
  };
}
