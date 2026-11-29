import {
  useEffect,
  useRef,
  type ReactNode,
} from 'react';

import { Icon } from './Icon';

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * True while any sheet is open, including one rendered inside the shell. Shell
 * shortcuts and other document listeners must stay quiet until it closes.
 */
export function isModalOpen(): boolean {
  return document.querySelector('dialog[open]') !== null;
}

/**
 * Centered dialog. Escape and the backdrop close it; Tab stays inside while it
 * is open and the previous focus returns on close.
 */
export function Modal({
  title,
  subtitle,
  children,
  footer,
  onClose,
  narrow = false,
  wide = false,
  label,
  className = '',
  closeText,
  closeDisabled = false,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  onClose: () => void;
  narrow?: boolean;
  wide?: boolean;
  label?: string;
  className?: string;
  closeText?: string;
  /** Disables the header close control; Escape and the backdrop still call `onClose`. */
  closeDisabled?: boolean;
}) {
  const sheet = useRef<HTMLDialogElement>(null);
  const returnTo = useRef<HTMLElement | null>(null);

  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    returnTo.current = document.activeElement as HTMLElement | null;
    const node = sheet.current;
    if (node === null) {
      return;
    }
    // A native modal dialog makes the rest of the document inert, including a
    // sheet's own screen. jsdom has no showModal, so mark the dialog open by
    // hand there; the shortcut guards read `dialog[open]` either way.
    const native = typeof node.showModal === 'function';
    if (native) {
      node.showModal();
    } else {
      node.setAttribute('open', '');
    }
    const first =
      node.querySelector<HTMLElement>(
        'input:not([disabled]), textarea:not([disabled]), select:not([disabled])',
      ) ??
      node.querySelector<HTMLElement>(FOCUSABLE) ??
      node;
    first?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        // Escape is a close request, not a dismissal: cancel the native close
        // so a sheet whose owner refuses stays open and visible.
        event.preventDefault();
        event.stopPropagation();
        closeRef.current();
        return;
      }
      if (event.key !== 'Tab') {
        return;
      }
      const focusable = Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
        (element) => element.offsetParent !== null,
      );
      if (focusable.length === 0) {
        // Every control may be disabled mid-write. Keep focus on the sheet so
        // Tab cannot walk into the shell behind the dialog.
        event.preventDefault();
        node.focus();
        return;
      }
      const active = document.activeElement;
      const firstItem = focusable[0];
      const lastItem = focusable[focusable.length - 1];
      if (!node.contains(active)) {
        event.preventDefault();
        (event.shiftKey ? lastItem : firstItem).focus();
      } else if (event.shiftKey && active === firstItem) {
        event.preventDefault();
        lastItem?.focus();
      } else if (!event.shiftKey && active === lastItem) {
        event.preventDefault();
        firstItem?.focus();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('keydown', onKey);
      if (native) {
        if (node.open) {
          node.close();
        }
      } else {
        node.removeAttribute('open');
      }
      returnTo.current?.focus();
    };
  }, []);

  return (
    <dialog
      className="overlay"
      role="dialog"
      aria-modal="true"
      aria-label={label}
      ref={sheet}
      tabIndex={-1}
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div
        className={
          wide
            ? `sheet sheet--wide ${className}`
            : narrow
              ? `sheet sheet--narrow ${className}`
              : `sheet ${className}`
        }
      >
        <div className="sheet__head">
          <div className="stack" style={{ gap: 4 }}>
            <div className="dialog-title">{title}</div>
            {subtitle !== undefined && <div className="caption">{subtitle}</div>}
          </div>
          {closeText === undefined ? (
            <button
              type="button"
              className="close"
              aria-label="Close"
              disabled={closeDisabled}
              onClick={onClose}
            >
              <Icon name="close" size={16} />
            </button>
          ) : (
            <button
              type="button"
              className="btn btn--sm"
              disabled={closeDisabled}
              onClick={onClose}
            >
              {closeText}
            </button>
          )}
        </div>
        <div className="sheet__body">{children}</div>
        {footer !== undefined && <div className="sheet__foot">{footer}</div>}
      </div>
    </dialog>
  );
}
