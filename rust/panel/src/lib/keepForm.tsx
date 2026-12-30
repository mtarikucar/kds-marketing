import { forwardRef, useEffect, useState, type FormHTMLAttributes } from 'react';
import { useBlocker } from 'react-router-dom';
import { DiscardDialog } from '@/components/ui';
import { anyUnsaved, useTyped } from '@/components/ui/typed';

/** A form of its own on a page: what was typed in it is not lost to a stray click on the menu. */
export const KeepForm = forwardRef<HTMLFormElement, FormHTMLAttributes<HTMLFormElement>>((props, ref) => (
  <form ref={ref} {...useTyped().on} {...props} />
));
KeepForm.displayName = 'KeepForm';

let ask: ((go: () => void) => void) | null = null;
/** Goes on within a page (another tab, another record) once nothing typed would be lost, or the person lets it go. */
export function leaveThen(go: () => void) {
  if (ask && anyUnsaved()) ask(go);
  else go();
}

/** Stands once in the shell: the router holds one question at a time. */
export function LeaveGuard() {
  const [next, setNext] = useState<{ go: () => void } | null>(null);
  // The sign-in page is where an ended session goes; that is not a choice to ask about.
  const blocker = useBlocker(({ currentLocation, nextLocation }) =>
    currentLocation.pathname !== nextLocation.pathname && !nextLocation.pathname.startsWith('/login') && anyUnsaved());
  useEffect(() => {
    ask = (go) => setNext({ go });
    const warn = (event: BeforeUnloadEvent) => {
      if (!anyUnsaved()) return;
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', warn);
    return () => {
      ask = null;
      window.removeEventListener('beforeunload', warn);
    };
  }, []);
  return (
    <DiscardDialog
      open={blocker.state === 'blocked' || next !== null}
      onKeep={() => { setNext(null); blocker.reset?.(); }}
      onDiscard={() => { setNext(null); if (next) next.go(); else blocker.proceed?.(); }}
    />
  );
}
