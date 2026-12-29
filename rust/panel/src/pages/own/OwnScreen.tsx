import { useEffect, useMemo, useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { getOwnScreen, runOwn } from '@/api/ownCode';
import { useSession } from '@/auth/useSession';
import { Callout, Skeleton, toast } from '@/components/ui';
import { OWN_CODE, isPanelPath, ownCodeError, plainly } from '@/lib/ownCode';
import { fill } from '@/pages/guide/words';
import { frameDocument } from './frame';
import { useOwnWords } from './words';

/** Whether the panel is dark, followed as it changes: the frame has its own document. */
function useDark(): boolean {
  const [dark, setDark] = useState(() => document.documentElement.classList.contains('dark'));
  useEffect(() => {
    const seen = new MutationObserver(() => setDark(document.documentElement.classList.contains('dark')));
    seen.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
    return () => seen.disconnect();
  }, []);
  return dark;
}

/** A screen of one of the business's own modules; with `preview`, of a proposal not agreed yet. */
export function OwnScreen({ module, name, preview, toolModule }: {
  module: string; name: string; preview?: number;
  /** The Jeeta module a tool belongs to, in the person's words. */
  toolModule?: (tool: string) => string;
}) {
  const { t, i18n } = useTranslation();
  const copy = useOwnWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const navigate = useNavigate();
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(320);
  const dark = useDark();
  const query = useQuery({ queryKey: [OWN_CODE, workspaceId, 'screen', module, name, preview ?? 0], queryFn: () => getOwnScreen(module, name, preview), retry: false });
  const html = query.data?.html;
  // `dark` is read by frameDocument from the page itself.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const source = useMemo(() => (html === undefined ? '' : frameDocument(html, i18n.language)), [html, i18n.language, dark]);
  // The document loads once; a second load means its code went to another address.
  const loads = useRef(0);
  const [left, setLeft] = useState(false);
  useEffect(() => { loads.current = 0; }, [source]);

  useEffect(() => {
    const heard = async (event: MessageEvent) => {
      const window = frame.current?.contentWindow;
      // Only this frame is answered: its origin is opaque, so it is known by its window.
      if (!window || event.source !== window || !event.data || typeof event.data !== 'object') return;
      const { id, fn, input, height: tall, open, escape } = event.data as Record<string, unknown>;
      if (typeof tall === 'number') return setHeight(Math.min(Math.max(tall + 4, 120), 20_000));
      // A key pressed inside the frame never reaches the panel, and Escape closes what holds it.
      if (escape === true) return void frame.current?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      if (typeof open === 'string') {
        if (isPanelPath(open)) navigate(open);
        return;
      }
      if (typeof id !== 'number' || typeof fn !== 'string') return;
      try {
        const out = await runOwn(module, fn, input ?? {}, preview);
        for (const at of new Set((out.would ?? []).map((w) => toolModule?.(w.tool) || w.tool))) toast.info(fill(copy.would, { module: at }));
        for (const d of out.done) if (!d.ok) toast.error(fill(copy.notDone, { why: plainly(d.error ?? '') }));
        // What it did in Jeeta shows on the pages behind it.
        if (out.done.length) void client.invalidateQueries({ predicate: (q) => q.queryKey[0] !== OWN_CODE });
        window.postMessage({ id, result: out.result }, '*');
      } catch (error) {
        window.postMessage({ id, error: ownCodeError(t, error) }, '*');
      }
    };
    globalThis.addEventListener('message', heard);
    return () => globalThis.removeEventListener('message', heard);
  }, [module, preview, client, navigate, t, copy, toolModule]);

  if (query.isError) return <Callout tone="danger">{copy.screenError}: {ownCodeError(t, query.error)}</Callout>;
  if (!query.data) return <Skeleton className="h-64 w-full" />;
  if (left) return <Callout tone="danger">{copy.screenLeft}</Callout>;
  return <iframe ref={frame} onLoad={() => { loads.current += 1; if (loads.current > 1) setLeft(true); }} title={query.data.title} sandbox="allow-scripts" srcDoc={source} style={{ height }} className="block w-full border-0" />;
}
