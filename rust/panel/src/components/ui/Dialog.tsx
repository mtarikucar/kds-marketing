import { forwardRef, useRef, useState } from 'react';
import * as DialogPrimitive from '@radix-ui/react-dialog';
import { X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { cn } from './cn';
import { Button } from './Button';
import { IconButton } from './IconButton';
import { useTyped } from './typed';

/**
 * Modal dialog built on @radix-ui/react-dialog. Radix supplies the accessible
 * behaviour (role="dialog", aria-modal, focus-trap, Escape-to-close, scroll
 * lock); these wrappers add the Console design-system styling. Re-exports the
 * unstyled primitives that need no styling (Root/Trigger/Portal/Close) verbatim.
 */
export const Dialog = DialogPrimitive.Root;
export const DialogTrigger = DialogPrimitive.Trigger;
export const DialogPortal = DialogPrimitive.Portal;
export const DialogClose = DialogPrimitive.Close;

export const DialogOverlay = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Overlay>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Overlay>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Overlay
    ref={ref}
    className={cn(
      'fixed inset-0 z-50 bg-black/50 backdrop-blur-sm',
      'data-[state=open]:animate-in data-[state=closed]:animate-out',
      'data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0',
      className,
    )}
    {...props}
  />
));
DialogOverlay.displayName = 'DialogOverlay';

/** Asks before what a person typed goes away. */
export function DiscardDialog({ open, onKeep, onDiscard }: { open: boolean; onKeep: () => void; onDiscard: () => void }) {
  const { t } = useTranslation();
  if (!open) return null;
  return (
    <Dialog open onOpenChange={(next) => { if (!next) onKeep(); }}>
      <DialogContent role="alertdialog" className="max-w-sm" aria-describedby={undefined}>
        <DialogHeader><DialogTitle>{t('kit.discard.title')}</DialogTitle></DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={onDiscard}>{t('kit.discard.drop')}</Button>
          <Button onClick={onKeep}>{t('kit.discard.keep')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/**
 * Keeps a dialog or a sheet open when a stray click, Escape or its X would throw away what was
 * typed in it, and asks. Its own Cancel is a decision already and does not ask.
 */
export function useKeepOpen() {
  const typed = useTyped<HTMLDivElement>();
  const close = useRef<HTMLButtonElement>(null);
  const leaving = useRef(false);
  const [asking, setAsking] = useState(false);
  const hold = (event: { defaultPrevented: boolean; preventDefault: () => void }) => {
    if (event.defaultPrevented || leaving.current || !typed.unsaved()) return;
    event.preventDefault();
    setAsking(true);
  };
  return {
    on: typed.on,
    hold,
    ask: (
      <>
        <DialogPrimitive.Close ref={close} hidden tabIndex={-1} />
        <DiscardDialog open={asking} onKeep={() => setAsking(false)} onDiscard={() => { leaving.current = true; close.current?.click(); leaving.current = false; setAsking(false); }} />
      </>
    ),
  };
}

export interface DialogContentProps
  extends React.ComponentPropsWithoutRef<typeof DialogPrimitive.Content> {
  /**
   * When `false`, the dialog cannot be dismissed: no close (X) button, and neither Escape nor a
   * click outside closes it; only an explicit button the caller renders does. For dialogs that
   * show a one-time secret, so it is not lost by a stray click.
   */
  dismissible?: boolean;
}

export const DialogContent = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Content>,
  DialogContentProps
>(({ className, children, dismissible = true, onEscapeKeyDown, onInteractOutside, onOpenAutoFocus, onCloseAutoFocus, ...props }, ref) => {
  const { t } = useTranslation();
  const opener = useRef<HTMLElement | null>(null);
  const keep = useKeepOpen();
  return (
    <DialogPortal>
      <DialogOverlay />
      <DialogPrimitive.Content
        ref={ref}
        className={cn(
          // w-[calc(100%-2rem)] keeps a 1rem gutter on every side on small screens
          // (plain w-full made dialogs touch both edges on mobile); max-w-lg caps it
          // on desktop. p-6 → p-4 on mobile so narrow phones aren't all padding.
          'fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] max-w-lg -translate-x-1/2 -translate-y-1/2 gap-4 overflow-y-auto',
          'rounded-xl border border-border bg-surface-raised p-4 shadow-xl sm:p-6',
          'data-[state=open]:animate-in data-[state=closed]:animate-out',
          'data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0',
          'data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95',
          className,
        )}
        onEscapeKeyDown={(event) => {
          if (!dismissible) event.preventDefault();
          onEscapeKeyDown?.(event);
          keep.hold(event);
        }}
        onInteractOutside={(event) => {
          if (!dismissible) event.preventDefault();
          onInteractOutside?.(event);
          keep.hold(event);
        }}
        onOpenAutoFocus={(event) => {
          // Controlled dialogs often have an ordinary button rather than DialogTrigger.
          // Remember it before the focus scope moves focus into this content.
          opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
          onOpenAutoFocus?.(event);
        }}
        onCloseAutoFocus={(event) => {
          onCloseAutoFocus?.(event);
          if (!event.defaultPrevented && opener.current?.isConnected && opener.current !== document.body) {
            event.preventDefault();
            opener.current.focus({ preventScroll: true });
          }
        }}
        {...keep.on}
        {...props}
      >
        {children}
        {keep.ask}
        {dismissible && (
          <DialogPrimitive.Close asChild>
            <IconButton
              aria-label={t('kit.close')}
              variant="ghost"
              size="sm"
              className="absolute end-4 top-4"
              onClick={keep.hold}
            >
              <X className="h-4 w-4" />
            </IconButton>
          </DialogPrimitive.Close>
        )}
      </DialogPrimitive.Content>
    </DialogPortal>
  );
});
DialogContent.displayName = 'DialogContent';

export function DialogHeader({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('flex min-w-0 flex-col gap-2 pe-9 text-start', className)} {...props} />;
}
DialogHeader.displayName = 'DialogHeader';

export function DialogFooter({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn('flex flex-col-reverse gap-2 sm:flex-row sm:justify-end', className)}
      {...props}
    />
  );
}
DialogFooter.displayName = 'DialogFooter';

export const DialogTitle = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Title>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Title>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Title
    ref={ref}
    className={cn('break-words font-display text-h3 text-foreground', className)}
    {...props}
  />
));
DialogTitle.displayName = 'DialogTitle';

export const DialogDescription = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Description>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Description>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Description
    ref={ref}
    className={cn('text-sm text-muted-foreground', className)}
    {...props}
  />
));
DialogDescription.displayName = 'DialogDescription';
