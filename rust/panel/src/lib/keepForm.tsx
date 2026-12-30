import { forwardRef, useEffect, useRef, type FormHTMLAttributes } from 'react';
import { useBlocker } from 'react-router-dom';
import { DiscardDialog } from '@/components/ui';
import { useTyped } from '@/components/ui/typed';

/** The open forms of the page, each saying whether it holds something not yet saved. */
const open = new Set<() => boolean>();
const anyUnsaved = () => [...open].some((unsaved) => unsaved());

/** Asks before the page is left while `unsaved()`; `LeaveGuard` asks inside the panel, the browser outside it. */
export function useAskBeforeLeaving(unsaved: () => boolean) {
  const latest = useRef(unsaved);
  latest.current = unsaved;
  useEffect(() => {
    const ask = () => latest.current();
    open.add(ask);
    return () => { open.delete(ask); };
  }, []);
}

/** A form of its own on a page: what was typed in it is not lost to a stray click on the menu. */
export const KeepForm = forwardRef<HTMLFormElement, FormHTMLAttributes<HTMLFormElement>>((props, ref) => {
  const typed = useTyped<HTMLFormElement>();
  useAskBeforeLeaving(typed.unsaved);
  return <form ref={ref} {...typed.on} {...props} />;
});
KeepForm.displayName = 'KeepForm';

/** Stands once in the shell: the router holds one question at a time. */
export function LeaveGuard() {
  // The sign-in page is where an ended session goes; that is not a choice to ask about.
  const blocker = useBlocker(({ currentLocation, nextLocation }) =>
    currentLocation.pathname !== nextLocation.pathname && !nextLocation.pathname.startsWith('/login') && anyUnsaved());
  useEffect(() => {
    const warn = (event: BeforeUnloadEvent) => {
      if (!anyUnsaved()) return;
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, []);
  return <DiscardDialog open={blocker.state === 'blocked'} onKeep={() => blocker.reset?.()} onDiscard={() => blocker.proceed?.()} />;
}
