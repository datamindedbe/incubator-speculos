---
status: implemented
date: 2026-12-17
elements:
- web-canvas
- web-layout
- web
feature: 2
level: code
session: 2
participants:
- specifier
- Eric
- Erik
- moderator
- Speaker 1
- Speaker 4
- Matt
- Tilly
- bellboy
- security
- implementer
---

# Code: Canvas.tsx reads the shared design tokens; layout, API and flow code stay as they are

## Context and problem statement

Feature 0002 wants a maintainable, better-looking UI. Decision 0009 keeps the Canvas as custom SVG on ELK and restyles it with the CSS custom properties in web/src/tokens.css. Decision 0006 moves the chat and panels to maintained libraries, and 0007 and 0008 leave the server and HTTP API unchanged. The room is now at the code level of the Canvas (#web-canvas).

## Decision

1) web/src/Canvas.tsx: fills, strokes, text, spacing and focus/selection colours for shapes, boundaries, edges, labels and flow highlights are read from the CSS custom properties of web/src/tokens.css, in light and dark. Hard-coded colour values are removed. Drawing logic, archetype shapes, roll-up edges, lens handling and flow playback stay as they are. 2) web/src/layout.ts (ELK, #web-layout): unchanged, so the same model still gives the same picture. 3) web/src/theme.ts and web/src/styles.css: the light/dark switch and the base styles provide the token values the Canvas consumes. They gain no Canvas-specific logic. 4) web/src/api.ts, web/src/types.ts and the server crates: unchanged. 5) web/src/tokens.css is new and is created by the Implementer's work for 0006. It is not in the repository on main yet, so the Canvas change only works once that work is merged.

## Contract

No new or changed interfaces. Canvas still takes the same view JSON from web/src/api.ts and the same layout result from web/src/layout.ts. The only contract is styling: the custom property names in web/src/tokens.css, which the Canvas, the Radix UI panels and the CopilotKit chat all consume.

## Consequences

The Canvas keeps its deterministic layout and behaviour and looks like the rest of the UI. Until tokens.css is on main, the code level cannot be seen or verified from main. The light and dark check by a person (decision 0009, point 6) remains the gate for marking 0006 implemented. The Canvas has no code-level elements in the model yet, and this decision adds none.
