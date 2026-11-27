import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from 'react';

/** Closes a popover on outside pointer press and Escape. */
export function useDismiss<T extends HTMLElement>(open: boolean, close: () => void) {
  const ref = useRef<T>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onPointer = (event: PointerEvent) => {
      if (ref.current !== null && !ref.current.contains(event.target as Node)) {
        close();
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        close();
      }
    };
    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open, close]);

  return ref;
}

export function Dropdown({
  label,
  trigger,
  children,
  align = 'left',
  className = '',
}: {
  label: string;
  trigger: (props: {
    onClick: () => void;
    'aria-expanded': boolean;
    'aria-haspopup': 'menu';
  }) => ReactNode;
  children: (close: () => void) => ReactNode;
  align?: 'left' | 'right';
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const close = useCallback(() => setOpen(false), []);
  const ref = useDismiss<HTMLDivElement>(open, close);

  return (
    <div className={`dropdown ${className}`} ref={ref}>
      {trigger({
        onClick: () => setOpen((value) => !value),
        'aria-expanded': open,
        'aria-haspopup': 'menu',
      })}
      {open && (
        <div
          className={`menu menu--${align}`}
          role="menu"
          aria-label={label}
          id={id}
          onClick={(event) => {
            if ((event.target as HTMLElement).closest('[role="menuitem"]') !== null) {
              close();
            }
          }}
        >
          {children(close)}
        </div>
      )}
    </div>
  );
}

export function MenuItem({
  children,
  hint,
  onClick,
  disabled = false,
  danger = false,
}: {
  children: ReactNode;
  hint?: string;
  onClick?: () => void;
  disabled?: boolean;
  danger?: boolean;
}) {
  const hintId = useId();
  return (
    <button
      type="button"
      role="menuitem"
      className={danger ? 'menu-item menu-item--danger' : 'menu-item'}
      onClick={onClick}
      disabled={disabled}
      // The visible key is hidden from the name, but a direct
      // aria-describedby reference still contributes its text.
      aria-describedby={hint === undefined ? undefined : hintId}
    >
      <span>{children}</span>
      {hint !== undefined && (
        <kbd id={hintId} aria-hidden="true">
          {hint}
        </kbd>
      )}
    </button>
  );
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return <div className="menu-label">{children}</div>;
}

export function MenuSeparator() {
  return <div className="menu-sep" role="separator" />;
}
