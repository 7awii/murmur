/**
 * SOURCE OF TRUTH KEYWORDS: Sheet, SheetProps, sheet-backdrop, surface-scrim,
 *   modal-sheet, read-and-dismiss
 * WHAT:  A centred glass sheet over a dimmed window: a title, a scrolling body
 *        slot and a footer slot. Closes on Escape, on the backdrop, or through
 *        whatever the footer does.
 * WHY:   One sheet for read-and-dismiss content (docs/04 §11 "Sheet"), so a
 *        second one-time message is a use of this, not a second modal. Every
 *        word and action arrives as a prop or slot; the component holds no copy.
 *        Enters on the `panel` spring, or a fade under reduced motion, through
 *        lib/motion — never a literal spring.
 * WHERE: The What's new sheet in app/dashboard/whats-new. Exported through
 *        components/global/index.ts.
 */

import { useRef, type ReactNode } from "react";
import { motion, useReducedMotion } from "framer-motion";
import { transitionFor } from "@/lib/motion";
import { useDismiss } from "@/lib/use-dismiss";
import { cn } from "@/lib/utils";
import { GlassPanel } from "../glass-panel";
import { ScrollArea } from "../scroll-area";

export interface SheetProps {
  open: boolean;
  title: ReactNode;
  /** One line under the title. */
  description?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  onClose: () => void;
  className?: string;
}

export function Sheet({ open, title, description, children, footer, onClose, className }: SheetProps) {
  const panel = useRef<HTMLDivElement>(null);
  const reduced = useReducedMotion() ?? false;
  useDismiss(open, panel, onClose);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6">
      <motion.div
        role="dialog"
        aria-modal="true"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        transition={transitionFor("panel", reduced)}
        className="flex max-h-[var(--sheet-max-height)] w-full max-w-[var(--sheet-max-width)]"
      >
        <GlassPanel
          ref={panel}
          material="elevated"
          className={cn("hairline flex w-full flex-col shadow-panel", className)}
        >
          <header className="flex flex-col gap-1 px-5 pt-5 pb-3">
            <h2 dir="auto" className="text-heading text-text-primary">
              {title}
            </h2>
            {description ? (
              <p dir="auto" className="text-body text-text-secondary">
                {description}
              </p>
            ) : null}
          </header>
          <ScrollArea className="min-h-0 flex-1" contentClassName="px-5 pb-4">
            {children}
          </ScrollArea>
          {footer ? <footer className="flex justify-end gap-2 px-5 pb-5">{footer}</footer> : null}
        </GlassPanel>
      </motion.div>
    </div>
  );
}
