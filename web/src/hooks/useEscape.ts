import { useEffect, useRef } from 'react';

/** Calls `onEscape` when Escape is pressed while `active` is true (dialogs close on Escape). */
export function useEscape(onEscape: () => void, active: boolean = true): void {
  const handler = useRef(onEscape);
  handler.current = onEscape;
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') handler.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [active]);
}
