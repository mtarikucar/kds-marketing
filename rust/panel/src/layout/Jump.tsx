import { useDeferredValue, useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Search, UserRound, UserSearch, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useLocation, useNavigate } from 'react-router-dom';
import { searchPeople } from '@/api/inbox';
import { listProspects } from '@/api/prospects';
import { useSession } from '@/auth/useSession';
import { leaveThen } from '@/lib/keepForm';
import { cn, Dialog, DialogContent, DialogTitle } from '@/components/ui';

export interface JumpTo { to: string; label: string; Icon: LucideIcon; note?: string }

const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform);
/** The fewest letters a person is looked for with. */
const ENOUGH = 2;
const FEW = 6;
const plain = (s: string) => s.normalize('NFKD').replace(/\p{M}/gu, '').replace(/ı/g, 'i').toLowerCase();

/** Asks once the typing rests, so every letter is not a request. */
function useRested(value: string, ms = 250): string {
  const [rested, setRested] = useState(value);
  useEffect(() => {
    const wait = window.setTimeout(() => setRested(value), ms);
    return () => window.clearTimeout(wait);
  }, [value, ms]);
  return rested;
}

function JumpList({ pages, people, prospects, onGo }: { pages: JumpTo[]; people: boolean; prospects: boolean; onGo: (to: string) => void }) {
  const { t } = useTranslation();
  const id = useId();
  const workspaceId = useSession().data?.current_workspace;
  const [typed, setTyped] = useState('');
  const [at, setAt] = useState(0);
  const words = useDeferredValue(plain(typed.trim()));
  const asked = useRested(typed.trim());
  const rested = typed.trim() === asked;
  const enough = asked.length >= ENOUGH;
  const found = useQuery({ queryKey: ['jump', workspaceId, 'people', asked], queryFn: () => searchPeople(asked, FEW), enabled: people && enough, staleTime: 30_000 });
  const pool = useQuery({ queryKey: ['jump', workspaceId, 'prospects', asked], queryFn: () => listProspects({ q: asked, limit: FEW }), enabled: prospects && enough, staleTime: 30_000 });
  // Names stand only for the letters typed now, and both searches together: a row never moves once shown.
  const settled = enough && rested && !found.isLoading && !pool.isLoading;
  const groups = [
    { name: t('jump.pages'), rows: pages.filter((p) => plain(p.label).includes(words)) },
    { name: t('jump.people'), rows: settled ? (found.data ?? []).map((p) => ({ to: `/inbox?person=${encodeURIComponent(p.id)}`, label: p.display_name || p.company, note: p.display_name ? p.company : undefined, Icon: UserRound })) : [] },
    { name: t('jump.prospects'), rows: settled ? (pool.data?.items ?? []).map((p) => ({ to: `/prospects/${encodeURIComponent(p.id)}`, label: p.business_name, note: p.city ?? undefined, Icon: UserSearch })) : [] },
  ].filter((g) => g.rows.length > 0) as { name: string; rows: JumpTo[] }[];
  const rows = groups.flatMap((g) => g.rows);
  const active = Math.min(at, rows.length - 1);
  const looking = typed.trim().length >= ENOUGH && !settled;
  const failed = settled && (found.isError || pool.isError);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (rows.length) setAt((active + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length);
    } else if (e.key === 'Enter' && rows[active]) {
      e.preventDefault();
      onGo(rows[active].to);
    }
  };
  let n = -1;
  return (
    <>
      <div className="flex items-center gap-3 border-b border-border ps-4 pe-14">
        <Search aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
        <input autoFocus type="text" role="combobox" aria-expanded={rows.length > 0} aria-controls={`${id}-list`} aria-activedescendant={rows.length ? `${id}-${active}` : undefined} aria-autocomplete="list"
          aria-label={t('jump.title')} placeholder={t('jump.placeholder')} autoComplete="off" spellCheck={false} value={typed}
          onChange={(e) => { setTyped(e.target.value); setAt(0); }} onKeyDown={onKeyDown}
          className="h-14 min-w-0 flex-1 bg-transparent text-base outline-none placeholder:text-muted-foreground" />
      </div>
      <div id={`${id}-list`} role="listbox" aria-label={t('jump.title')} className="max-h-[min(24rem,60dvh)] overflow-y-auto p-2">
        {groups.map((g, i) => (
          <div key={g.name} role="group" aria-labelledby={`${id}-g${i}`} className="pb-1">
            <p id={`${id}-g${i}`} className="px-3 pb-1 pt-2 text-xs font-medium text-muted-foreground">{g.name}</p>
            {g.rows.map((row) => {
              const k = ++n;
              const on = k === active;
              return (
                <div key={row.to} id={`${id}-${k}`} role="option" aria-selected={on} ref={on ? (el) => el?.scrollIntoView?.({ block: 'nearest' }) : undefined}
                  onMouseMove={() => { if (!on) setAt(k); }} onClick={() => onGo(row.to)}
                  className={cn('flex min-h-10 cursor-pointer items-center gap-3 rounded-md px-3 text-sm touch:min-h-11', on && 'bg-surface-muted')}>
                  <row.Icon aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
                  <span className="min-w-0 truncate font-medium">{row.label}</span>
                  {row.note && <span className="ms-auto min-w-0 truncate ps-3 text-xs text-muted-foreground">{row.note}</span>}
                </div>
              );
            })}
          </div>
        ))}
      </div>
      <p role="status" className={cn('px-5 pb-4 text-sm text-muted-foreground', !looking && !failed && rows.length > 0 && 'sr-only')}>
        {looking ? t('common.loading') : failed ? t('jump.failed') : rows.length ? t('jump.found', { count: rows.length }) : t('jump.none')}
      </p>
    </>
  );
}

/** Goes to a page, a person or a prospect by name: Ctrl K (⌘ K), or the button in the menu. */
export function Jump({ pages, people, prospects, open, onOpenChange }: { pages: JumpTo[]; people: boolean; prospects: boolean; open: boolean; onOpenChange: (open: boolean) => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const went = useRef(false);
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (!(IS_MAC ? e.metaKey : e.ctrlKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== 'k') return;
      e.preventDefault();
      // An open dialog is finished or closed first.
      if (open) onOpenChange(false);
      else if (!document.querySelector('[role="dialog"], [role="alertdialog"]')) onOpenChange(true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onOpenChange]);
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent aria-describedby={undefined} className="top-[12dvh] max-w-xl translate-y-0 gap-0 overflow-hidden p-0 sm:p-0"
        onCloseAutoFocus={(e) => {
          // On the page gone to, the keyboard starts in the page, not in the menu it was called from.
          if (!went.current) return;
          went.current = false;
          e.preventDefault();
          document.getElementById('main-content')?.focus({ preventScroll: true });
        }}>
        <DialogTitle className="sr-only">{t('jump.title')}</DialogTitle>
        <JumpList pages={pages} people={people} prospects={prospects} onGo={(to) => {
          went.current = true;
          onOpenChange(false);
          // Leaving the page is asked about by the guard; another place on the same page is asked here.
          if (to.split('?')[0] === pathname) leaveThen(() => navigate(to));
          else navigate(to);
        }} />
      </DialogContent>
    </Dialog>
  );
}

export function JumpButton({ collapsed = false, onOpen }: { collapsed?: boolean; onOpen: () => void }) {
  const { t } = useTranslation();
  const keys = IS_MAC ? '⌘ K' : 'Ctrl K';
  return (
    <button type="button" onClick={onOpen} title={collapsed ? `${t('jump.title')} (${keys})` : undefined} aria-label={collapsed ? t('jump.title') : undefined} aria-keyshortcuts={IS_MAC ? 'Meta+K' : 'Control+K'}
      className={cn('flex min-h-9 w-full items-center gap-2.5 rounded-md px-2.5 text-sm text-muted-foreground hover:bg-surface-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring touch:min-h-11', collapsed && 'justify-center px-0')}>
      <Search aria-hidden="true" className="h-4 w-4 shrink-0" />
      {!collapsed && <>{t('jump.title')}<kbd className="ms-auto font-sans text-xs touch:hidden">{keys}</kbd></>}
    </button>
  );
}
