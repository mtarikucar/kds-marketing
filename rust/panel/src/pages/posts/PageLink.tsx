import { useState, type ReactNode } from 'react';
import { useMutation } from '@tanstack/react-query';
import { MessageCircle } from 'lucide-react';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { Button, Dialog, DialogContent, DialogDescription, DialogTitle, Skeleton, type ButtonProps } from '@/components/ui';
import { can } from '@/lib/roles';
import { StudioError } from '../StudioShared';

export interface PageLinkCopy { open: string; title: string; body: string; link: string; whatsapp: string; message: string; renew: string; close: string; closed: string; reopen: string }

/** What the owner does with a link: opens it, replaces its address, closes it, or changes `L`. */
export interface PageLinkAsk<L> { what: 'open' | 'renew' | 'close'; change?: Partial<L> }

/**
 * The button and the dialog of a page opened by its link alone (the shoot page, the plan page):
 * the link is opened when asked for, copied or sent on. An owner's or a manager's to give away.
 */
export function PageLinkButton<L extends { path: string | null }>({ copy, permission, icon, button, ask, children }: {
  copy: PageLinkCopy;
  permission: Parameters<typeof can>[1];
  icon: ReactNode;
  button?: Pick<ButtonProps, 'className' | 'variant' | 'size'>;
  ask: (a: PageLinkAsk<L>) => Promise<L>;
  /** What the link lets its holder do, under the address. */
  children?: (link: L, change: (c: Partial<L>) => void, pending: boolean) => ReactNode;
}) {
  const session = useSession();
  const [shown, setShown] = useState(false);
  const [held, setHeld] = useState<L | null>(null);
  const link = useMutation({ mutationFn: ask, onSuccess: setHeld });
  const role = session.data?.memberships.find((m) => m.workspace_id === session.data?.current_workspace)?.role_key;
  // `human_approver` on the server.
  if (!can(session.data, permission) || (role !== 'owner' && role !== 'manager')) return null;
  const url = held?.path ? `${window.location.origin}${held.path}` : null;
  return (
    <>
      <Button size="sm" variant="outline" {...button} onClick={() => { setShown(true); link.mutate({ what: 'open' }); }}>{icon}{copy.open}</Button>
      <Dialog open={shown} onOpenChange={setShown}>
        <DialogContent className="max-w-md">
          <DialogTitle>{copy.title}</DialogTitle>
          <DialogDescription>{copy.body}</DialogDescription>
          <StudioError error={link.error} />
          {link.isPending && !held ? <Skeleton className="h-10 w-full" /> : url && held ? (
            <>
              <CopyField label={copy.link} value={url} />
              {children?.(held, (change) => link.mutate({ what: 'open', change }), link.isPending)}
              <Button asChild>
                <a href={`https://wa.me/?text=${encodeURIComponent(`${copy.message} ${url}`)}`} target="_blank" rel="noreferrer"><MessageCircle aria-hidden="true" className="h-4 w-4" />{copy.whatsapp}</a>
              </Button>
              <div className="flex justify-between">
                <Button size="sm" variant="ghost" className="text-danger" disabled={link.isPending} onClick={() => link.mutate({ what: 'close' })}>{copy.close}</Button>
                <Button size="sm" variant="ghost" disabled={link.isPending} onClick={() => link.mutate({ what: 'renew' })}>{copy.renew}</Button>
              </div>
            </>
          ) : held && (
            <div className="flex items-center justify-between gap-3 text-sm text-muted-foreground">{copy.closed}<Button size="sm" variant="outline" loading={link.isPending} onClick={() => link.mutate({ what: 'open' })}>{copy.reopen}</Button></div>
          )}
        </DialogContent>
      </Dialog>
    </>
  );
}
