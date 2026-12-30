import { forwardRef, useRef } from 'react';
import * as DialogPrimitive from '@radix-ui/react-dialog';
import { cva, type VariantProps } from 'class-variance-authority';
import { X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { cn } from './cn';
import { useKeepOpen } from './Dialog';
import { IconButton } from './IconButton';

/**
 * Sheet — a slide-in panel (drawer) built on the same accessible
 * @radix-ui/react-dialog primitive as Dialog, so it inherits role="dialog",
 * aria-modal, focus-trap and Escape-to-close. The panel slides from one of four
 * edges via the `side` cva variant; ideal for mobile navigation and side drawers.
 */
export const Sheet = DialogPrimitive.Root;
export const SheetTrigger = DialogPrimitive.Trigger;
export const SheetPortal = DialogPrimitive.Portal;
export const SheetClose = DialogPrimitive.Close;

export const SheetOverlay = forwardRef<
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
SheetOverlay.displayName = 'SheetOverlay';

const sheet = cva(
  cn(
    'fixed z-50 flex max-h-dvh flex-col gap-4 overflow-y-auto overscroll-contain border-border bg-surface-raised p-4 shadow-xl sm:p-6',
    // The last line clears a phone's home indicator (0 unless the page is laid under it).
    'pb-[calc(1rem+env(safe-area-inset-bottom))] sm:pb-[calc(1.5rem+env(safe-area-inset-bottom))]',
    'data-[state=open]:animate-in data-[state=closed]:animate-out',
    'data-[state=open]:duration-slow data-[state=closed]:duration-base data-[state=closed]:ease-standard data-[state=open]:ease-standard',
  ),
  {
    variants: {
      side: {
        top: 'inset-x-0 top-0 border-b data-[state=closed]:slide-out-to-top data-[state=open]:slide-in-from-top',
        bottom:
          'inset-x-0 bottom-0 border-t data-[state=closed]:slide-out-to-bottom data-[state=open]:slide-in-from-bottom',
        left: 'inset-y-0 start-0 h-dvh w-full max-w-sm border-e data-[state=closed]:slide-out-to-left data-[state=open]:slide-in-from-left',
        right:
          'inset-y-0 end-0 h-dvh w-full max-w-sm border-s data-[state=closed]:slide-out-to-right data-[state=open]:slide-in-from-right',
      },
    },
    defaultVariants: { side: 'right' },
  },
);

export interface SheetContentProps
  extends React.ComponentPropsWithoutRef<typeof DialogPrimitive.Content>,
    VariantProps<typeof sheet> {
  /** Hide the built-in top-end close button (e.g. when the panel's own content
   *  provides dismissal, like a nav drawer that closes on item select). The
   *  panel is still closable via Escape and overlay click. */
  hideClose?: boolean;
}

export const SheetContent = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Content>,
  SheetContentProps
>(({ side = 'right', className, children, hideClose, onEscapeKeyDown, onInteractOutside, onOpenAutoFocus, onCloseAutoFocus, ...props }, ref) => {
  const { t } = useTranslation();
  const opener = useRef<HTMLElement | null>(null);
  const keep = useKeepOpen();
  return (
    <SheetPortal>
      <SheetOverlay />
      <DialogPrimitive.Content ref={ref} className={cn(sheet({ side }), className)}
        onEscapeKeyDown={(event) => { onEscapeKeyDown?.(event); keep.hold(event); }}
        onInteractOutside={(event) => { onInteractOutside?.(event); keep.hold(event); }}
        onOpenAutoFocus={(event) => {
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
        {...props}>
        {children}
        {keep.ask}
        {!hideClose && (
          <DialogPrimitive.Close asChild>
            <IconButton aria-label={t('kit.close')} variant="ghost" size="sm" className="absolute end-4 top-4" onClick={keep.hold}>
              <X className="h-4 w-4" />
            </IconButton>
          </DialogPrimitive.Close>
        )}
      </DialogPrimitive.Content>
    </SheetPortal>
  );
});
SheetContent.displayName = 'SheetContent';

export function SheetHeader({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('flex min-w-0 flex-col gap-2 pe-9 text-start', className)} {...props} />;
}
SheetHeader.displayName = 'SheetHeader';

export function SheetFooter({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn('mt-auto flex flex-col-reverse gap-2 sm:flex-row sm:justify-end', className)}
      {...props}
    />
  );
}
SheetFooter.displayName = 'SheetFooter';

export const SheetTitle = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Title>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Title>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Title
    ref={ref}
    className={cn('font-display text-h3 text-foreground', className)}
    {...props}
  />
));
SheetTitle.displayName = 'SheetTitle';

export const SheetDescription = forwardRef<
  React.ElementRef<typeof DialogPrimitive.Description>,
  React.ComponentPropsWithoutRef<typeof DialogPrimitive.Description>
>(({ className, ...props }, ref) => (
  <DialogPrimitive.Description
    ref={ref}
    className={cn('text-sm text-muted-foreground', className)}
    {...props}
  />
));
SheetDescription.displayName = 'SheetDescription';
