import type { ReactNode } from 'react';

import type { Toast } from '../data/WorkspaceProvider';
import { Icon } from './Icon';

export function StatusDot({
  tone = 'success',
  children,
}: {
  tone?: 'success' | 'warning' | 'error' | 'neutral';
  children: ReactNode;
}) {
  return (
    <span className="status">
      <span className={tone === 'neutral' ? 'dot' : `dot dot--${tone}`} />
      <span className={tone === 'neutral' ? 'status__text muted' : `status__text status__text--${tone}`}>
        {children}
      </span>
    </span>
  );
}

export function Blocker({
  title,
  code,
  children,
}: {
  title: string;
  code: string;
  children?: ReactNode;
}) {
  return (
    <div className="blocker">
      <div className="grow stack" style={{ gap: 3 }}>
        <h3>{title}</h3>
        {children !== undefined && <p className="caption">{children}</p>}
        <code style={{ color: 'var(--warning)' }}>{code}</code>
      </div>
    </div>
  );
}

export function Toasts({
  toasts,
  onDismiss,
}: {
  toasts: Toast[];
  onDismiss: (id: number) => void;
}) {
  if (toasts.length === 0) {
    return null;
  }
  return (
    <div className="toasts" aria-live="polite" aria-atomic="false">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={toast.tone === 'error' ? 'toast toast--error' : 'toast'}
          role="status"
        >
          <Icon
            name={toast.tone === 'error' ? 'warning' : 'info'}
            size={14}
            style={{ marginTop: 2, color: toast.tone === 'error' ? 'var(--error)' : 'var(--accent)' }}
          />
          <span className="grow">{toast.message}</span>
          <button
            type="button"
            className="close"
            aria-label="Dismiss"
            onClick={() => onDismiss(toast.id)}
          >
            <Icon name="close" size={12} />
          </button>
        </div>
      ))}
    </div>
  );
}
