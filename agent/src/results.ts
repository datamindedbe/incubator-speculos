import type { AbstractAgent } from '@ag-ui/client';
import { EventType, type BaseEvent, type Message, type RunAgentInput } from '@ag-ui/core';
import { map, type Observable } from 'rxjs';

// What leaves the agent of a tool's output (decisions 0016 and 0023): at most
// 2,000 characters plus a marker, without secrets from our environment.

const LIMIT = 2000;
const MARKER = /… \[truncated, \d+ more characters\]$/;

// ponytail: goes by variable name; a secret the CLI reads from elsewhere is not caught.
const secrets = Object.entries(process.env)
  .filter(([name, value]) => /KEY|TOKEN|SECRET|PASSW|CREDENTIAL/i.test(name) && value && value.length >= 8)
  .map(([, value]) => value as string)
  .sort((a, b) => b.length - a.length);

export function cleanResult(text: string): string {
  for (const secret of secrets) text = text.replaceAll(secret, '[hidden]');
  // The browser sends earlier results back, and the snapshot repeats them: cut once.
  if (text.length <= LIMIT || (MARKER.test(text) && text.replace(MARKER, '').length <= LIMIT)) return text;
  return `${text.slice(0, LIMIT)}… [truncated, ${text.length - LIMIT} more characters]`;
}

// Results can also be a list of parts (text, images); those go out as cut JSON.
const clean = (content: unknown) => cleanResult(typeof content === 'string' ? content : JSON.stringify(content) ?? '');

export function cleanEvent(event: BaseEvent): BaseEvent {
  if (event.type === EventType.TOOL_CALL_RESULT) {
    // rawEvent holds the whole result again.
    const { rawEvent: _, ...rest } = event as BaseEvent & { content: unknown };
    return { ...rest, content: clean(rest.content) } as BaseEvent;
  }
  if (event.type === EventType.MESSAGES_SNAPSHOT) {
    const { messages } = event as BaseEvent & { messages: Message[] };
    return { ...event, messages: messages.map((m) => (m.role === 'tool' ? { ...m, content: clean(m.content) } : m)) } as BaseEvent;
  }
  return event;
}

/** AG-UI middleware for the chat agent. */
export const cleanResults = (input: RunAgentInput, next: AbstractAgent): Observable<BaseEvent> => next.run(input).pipe(map(cleanEvent));
