// Short notices in the corner, and confirmation before destructive actions.

export type Tone = 'info' | 'ok' | 'warn' | 'danger';
export interface Toast {
  id: number;
  tone: Tone;
  message: string;
}
export const toasts = $state<Toast[]>([]);
let next = 1;

export function notify(message: string, tone: Tone = 'info', ms = tone === 'danger' ? 8000 : 4000) {
  const id = next++;
  toasts.push({ id, tone, message });
  setTimeout(() => dismiss(id), ms);
}
export function dismiss(id: number) {
  const index = toasts.findIndex((toast) => toast.id === id);
  if (index >= 0) toasts.splice(index, 1);
}
/** Report a failed action with the server's message. */
export function failed(action: string, error: unknown) {
  const reason = error instanceof Error ? error.message : String(error);
  notify(`${action}: ${reason}`, 'danger');
}

export interface Confirmation {
  title: string;
  message: string;
  confirm: string;
  danger: boolean;
  resolve: (value: boolean) => void;
}

// `$state.raw` avoids wrapping `Confirmation` in a Svelte 5 deep reactive Proxy
// (where `dialog.current === entry` was always false in browsers, freezing
// confirmation dialogs open, issue #204); the monotonic id also guards against
// stale resolvers after a superseding confirmation.
class DialogState {
  current = $state.raw<Confirmation | null>(null);
}
export const dialog = new DialogState();
let nextDialog = 1;
let activeDialog = 0;

export function confirm(options: { title: string; message: string; confirm?: string; danger?: boolean }): Promise<boolean> {
  dialog.current?.resolve(false);
  return new Promise((resolve) => {
    const id = nextDialog++;
    activeDialog = id;
    let settled = false;
    const entry: Confirmation = {
      title: options.title,
      message: options.message,
      confirm: options.confirm ?? 'Continue',
      danger: options.danger ?? false,
      resolve: (value) => {
        if (settled) return;
        settled = true;
        if (activeDialog === id) {
          activeDialog = 0;
          dialog.current = null;
        }
        resolve(value);
      },
    };
    dialog.current = entry;
  });
}
