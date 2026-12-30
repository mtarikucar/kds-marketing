import { useEffect, useRef, useState, type HTMLAttributes } from 'react';
import { cn } from './cn';

/**
 * What may be wider than its place and scrolls sideways. While it does scroll, the keyboard
 * reaches it (then the arrow keys move it) and a screen reader hears its name.
 */
export function SideScroll({ label, className, ...props }: HTMLAttributes<HTMLDivElement> & { label: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  const look = () => { const el = box.current; if (el) setWide(el.scrollWidth > el.clientWidth + 1); };
  // What stands inside can grow without the box or its child changing size.
  useEffect(look);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const observer = new ResizeObserver(look);
    observer.observe(el);
    for (const child of el.children) observer.observe(child);
    return () => observer.disconnect();
  }, []);
  return (
    <div
      ref={box}
      className={cn('overflow-x-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring', className)}
      {...(wide ? { role: 'group', 'aria-label': label, tabIndex: 0 } : {})}
      {...props}
    />
  );
}
