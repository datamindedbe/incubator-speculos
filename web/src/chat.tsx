import { CopilotChat, CopilotKitProvider, useAgentContext, useDefaultRenderTool, useFrontendTool } from '@copilotkit/react-core/v2';
import '@copilotkit/react-core/v2/styles.css';
import { z } from 'zod';

// The chat is CopilotKit's, talking AG-UI to the agent sidecar (agent/). The
// agent changes the model through the speculos CLI; those changes reach this
// page over the normal live WebSocket. The tools below let it steer the view.

interface Props {
  url: string;
  view: string;
  viewTitle?: string;
  selected: { id: string; name: string; kind: string } | null;
  lens: string;
  rev: string | null;
  /** Open a view and/or select, centre and highlight a node; returns what happened. */
  onShow: (view?: string, select?: string) => string;
  onError: (message: string) => void;
}

export function ChatPanel({ url, onError, ...rest }: Props) {
  // The inspector loads from CopilotKit's servers in development; we use no
  // hosted service (decision 0006).
  return (
    <CopilotKitProvider runtimeUrl={url} enableInspector={false} onError={({ error }) => onError(`Chat agent: ${error.message}`)}>
      <Chat {...rest} />
    </CopilotKitProvider>
  );
}

function Chat({ view, viewTitle, selected, lens, rev, onShow }: Omit<Props, 'url' | 'onError'>) {
  useAgentContext({
    description: 'What the user is looking at in speculOS right now',
    value: { view, viewTitle: viewTitle ?? null, selected, lens, viewingOldRevision: rev },
  });

  // One tool, not two: the AG-UI Claude adapter cannot resume a run that
  // paused on several frontend tool calls at once.
  useFrontendTool(
    {
      name: 'show',
      description: 'Show the user something in their speculOS window: open a view and/or select an element, term or context by id (it is then centred and highlighted; without a view, the view it is drawn in opens). Views are keys like "landscape", "context:<system-id>", "containers:<system-id>", "components:<container-id>", "contextmap" or "domain:<context-id>" (see `speculos views`). Call it at most once per reply, as the last step.',
      parameters: z.object({ view: z.string().optional(), select: z.string().optional() }),
      handler: async ({ view, select }) => onShow(view, select),
    },
    [onShow],
  );

  // CopilotKit's own rows: calls in a row fold into one line that opens to each
  // call's arguments and result.
  useDefaultRenderTool();

  return <CopilotChat className="chat" labels={{ chatInputPlaceholder: 'Ask about the architecture, or ask for a change…' }} />;
}
