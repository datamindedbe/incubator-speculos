import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import { AlertDialog, Checkbox as RadixCheckbox, Label, Select as RadixSelect } from 'radix-ui';
import './ui.css';

// The widgets the panels share: Radix UI primitives with our design tokens
// (tokens.css). Behaviour (keyboard, focus, ARIA) is Radix's. Panels use
// Radix's Tabs, Accordion, Collapsible and Toggle directly.

const ReadOnly = createContext(false);

/**
 * Switches off every control inside it. The fieldset does that for native
 * controls; Radix menus open on pointer events, so they are told separately.
 */
export function ReadOnlyArea({ on, children }: { on: boolean; children: ReactNode }) {
  return (
    <ReadOnly.Provider value={on}>
      <fieldset className="plain" disabled={on}>
        {children}
      </fieldset>
    </ReadOnly.Provider>
  );
}

/** Points right; turns down inside an open Radix trigger. */
export function Caret() {
  return (
    <span className="caret" aria-hidden>
      <svg width="10" height="10" viewBox="0 0 10 10">
        <path d="M3.5 2l3 3-3 3" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </span>
  );
}

const Check = () => (
  <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
    <path d="M1.5 5.5l2.3 2.3 4.7-5.3" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

// Radix keeps '' for "nothing chosen", so an option that means "none" needs another value.
const NONE = '__none__';

/** A drop-down. An option with the value '' can be chosen to clear it. */
export function Select<T extends string>({ value, options, onChange, placeholder, label, title, disabled }: {
  value: T;
  options: readonly (T | { value: T; label: string })[];
  onChange: (value: T) => void;
  /** Shown while the value is not one of the options. */
  placeholder?: string;
  /** Accessible name, for a select outside a Field. */
  label?: string;
  title?: string;
  disabled?: boolean;
}) {
  const readOnly = useContext(ReadOnly);
  const items = options.map((o) => (typeof o === 'string' ? { value: o, label: o as string } : o));
  const known = items.some((o) => o.value === value);
  return (
    <RadixSelect.Root value={known ? value || NONE : ''} onValueChange={(v) => onChange((v === NONE ? '' : v) as T)} disabled={disabled || readOnly}>
      <RadixSelect.Trigger className="select" aria-label={label} title={title}>
        <RadixSelect.Value placeholder={placeholder} />
        <Caret />
      </RadixSelect.Trigger>
      <RadixSelect.Portal>
        <RadixSelect.Content className="select-menu" position="popper" sideOffset={4} collisionPadding={8}>
          <RadixSelect.Viewport>
            {items.map((o) => (
              <RadixSelect.Item key={o.value} value={o.value || NONE} className="select-item">
                <RadixSelect.ItemText>{o.label}</RadixSelect.ItemText>
                <RadixSelect.ItemIndicator>
                  <Check />
                </RadixSelect.ItemIndicator>
              </RadixSelect.Item>
            ))}
          </RadixSelect.Viewport>
        </RadixSelect.Content>
      </RadixSelect.Portal>
    </RadixSelect.Root>
  );
}

/** A labelled control. */
export function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Label.Root className="field">
      <span>{label}</span>
      {children}
    </Label.Root>
  );
}

/** A text field that commits when you leave it or press Enter. */
export function TextField({ label, value, onCommit, multiline, placeholder }: { label: string; value?: string; onCommit: (v: string) => void; multiline?: boolean; placeholder?: string }) {
  const [v, setV] = useState(value ?? '');
  useEffect(() => setV(value ?? ''), [value]);
  const commit = () => v !== (value ?? '') && onCommit(v);
  return (
    <Field label={label}>
      {multiline ? (
        <textarea value={v} placeholder={placeholder} rows={3} onChange={(e) => setV(e.target.value)} onBlur={commit} />
      ) : (
        <input value={v} placeholder={placeholder} onChange={(e) => setV(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
      )}
    </Field>
  );
}

export function Checkbox({ label, checked, onChange }: { label: string; checked: boolean; onChange: (checked: boolean) => void }) {
  const readOnly = useContext(ReadOnly);
  return (
    <Label.Root className="check">
      <RadixCheckbox.Root className="checkbox" checked={checked} disabled={readOnly} onCheckedChange={(c) => onChange(c === true)}>
        <RadixCheckbox.Indicator asChild>
          <Check />
        </RadixCheckbox.Indicator>
      </RadixCheckbox.Root>
      {label}
    </Label.Root>
  );
}

/** A button for something destructive: asks first. */
export function ConfirmButton({ children, question, onConfirm }: { children: ReactNode; question: string; onConfirm: () => void }) {
  return (
    <AlertDialog.Root>
      <AlertDialog.Trigger className="btn danger">{children}</AlertDialog.Trigger>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="dialog-overlay" />
        <AlertDialog.Content className="dialog">
          <AlertDialog.Title>{question}</AlertDialog.Title>
          <AlertDialog.Description>You can undo this with ⌘Z.</AlertDialog.Description>
          <div className="dialog-actions">
            <AlertDialog.Cancel className="btn">Cancel</AlertDialog.Cancel>
            <AlertDialog.Action className="btn danger" onClick={onConfirm}>Remove</AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
