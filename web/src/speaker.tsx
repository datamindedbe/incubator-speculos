// The moderator's voice on screen: the caption while it speaks, a speaker
// toggle (mutes this browser only) and the room setting that makes it speak.

import { useEffect, useState } from 'react';
import { api, report } from './api';
import { voice, type Speaking } from './tts';
import type { Settings } from './types';

export function ModeratorVoice({ settings }: { settings: Settings | null }) {
  const [speaking, setSpeaking] = useState<Speaking | null>(null);
  const [muted, setMuted] = useState(voice.muted);
  useEffect(() => voice.subscribe((s) => {
    setSpeaking(s);
    setMuted(voice.muted);
  }), []);
  if (!settings?.offers?.tts) return null;
  const on = settings.moderator?.voice ?? false;
  const setOn = (v: boolean) =>
    api.settings({ ...settings, moderator: { style: 'wim', voiceId: '', ...settings.moderator, voice: v } }).catch(report);
  return (
    <div className="moderator-voice" aria-live="polite">
      {speaking && (
        <div className="mv-caption">
          <b>Moderator</b> {speaking.text}
          <button className="btn small" onClick={() => voice.stop()} title="Stop this sentence">Stop</button>
        </div>
      )}
      <div className="mv-controls">
        <button
          className={`toggle${on ? ' on' : ''}`}
          title="The moderator speaks out loud, for everyone in the room (ElevenLabs)"
          onClick={() => setOn(!on)}
        >
          Moderator voice: {on ? 'on' : 'off'}
        </button>
        {on && (
          <button
            className={`toggle${muted ? '' : ' on'}`}
            title={muted ? 'Unmute the moderator in this browser' : 'Mute the moderator in this browser only'}
            aria-label={muted ? 'Unmute moderator' : 'Mute moderator'}
            onClick={() => voice.setMuted(!muted)}
          >
            {muted ? 'Muted here' : 'Sound on'}
          </button>
        )}
      </div>
    </div>
  );
}
