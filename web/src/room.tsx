import { AbstractAgent, EventType, type BaseEvent, type Message, type RunAgentInput } from '@ag-ui/client';
import { CopilotChat, CopilotKitProvider, useDefaultRenderTool } from '@copilotkit/react-core/v2';
import { useEffect, useMemo } from 'react';
import { Observable } from 'rxjs';
import { api } from './api';
import type { Segment } from './types';

// The room's conversation, drawn by CopilotKit. People's turns (spoken or
// typed), the agent's reasoning and tool calls, and SpeculOS's lines are one
// AG-UI message list, built from the transcript the server sends everyone.

/** The transcript as AG-UI messages. */
export function toMessages(transcript: Segment[]): Message[] {
  const out: Message[] = [];
  for (const s of transcript) {
    const people = s.source !== 'speculos' && !s.source.startsWith('agent:');
    if (people) out.push({ id: `s${s.id}`, role: 'user', content: `${s.speaker}: ${s.text}` });
    else if (s.tool?.reasoning) out.push({ id: `s${s.id}`, role: 'reasoning', content: s.text } as Message);
    else if (s.tool) {
      const call = String(s.tool.id ?? s.id);
      out.push({
        id: `s${s.id}`,
        role: 'assistant',
        content: '',
        toolCalls: [{ id: call, type: 'function', function: { name: String(s.tool.name), arguments: JSON.stringify(s.tool.input ?? {}) } }],
      });
      out.push({ id: `r${s.id}`, role: 'tool', toolCallId: call, content: String(s.tool.result ?? '') });
    } else out.push({ id: `s${s.id}`, role: 'assistant', content: s.speaker === 'SpeculOS' ? s.text : `**${s.speaker}:** ${s.text}` });
  }
  return out;
}

/** Typing in the chat is a turn in the room; the answer comes back through the transcript. */
class RoomAgent extends AbstractAgent {
  name = 'Keyboard';
  run(input: RunAgentInput): Observable<BaseEvent> {
    const last = input.messages.at(-1);
    const text = typeof last?.content === 'string' ? last.content : '';
    return new Observable<BaseEvent>((sub) => {
      sub.next({ type: EventType.RUN_STARTED, threadId: input.threadId, runId: input.runId } as BaseEvent);
      api
        .say(text, this.name)
        .catch(() => {})
        .finally(() => {
          sub.next({ type: EventType.RUN_FINISHED, threadId: input.threadId, runId: input.runId } as BaseEvent);
          sub.complete();
        });
    });
  }
}

export function RoomChat({ transcript, name }: { transcript: Segment[]; name: string }) {
  const agent = useMemo(() => new RoomAgent({ threadId: 'room' }), []);
  agent.name = name || 'Keyboard';
  useEffect(() => agent.setMessages(toMessages(transcript)), [agent, transcript]);
  return (
    <CopilotKitProvider selfManagedAgents={{ default: agent }} enableInspector={false}>
      <Room />
    </CopilotKitProvider>
  );
}

function Room() {
  useDefaultRenderTool();
  return <CopilotChat className="chat room-chat" labels={{ chatInputPlaceholder: 'Say something (typed)…' }} />;
}
