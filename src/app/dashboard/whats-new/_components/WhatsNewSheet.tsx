/**
 * SOURCE OF TRUTH KEYWORDS: WhatsNewSheet, getWhatsNew, markWhatsNewSeen,
 *   one-time-whats-new, after-update-sheet
 * WHAT:  The one-time sheet after an update: the notes for every release the
 *        user has not seen yet. "Got it" (or Escape / the backdrop) records
 *        the running version as seen so it never shows again.
 * WHY:   Rust decides whether there is anything to show (get_whats_new) and
 *        records that it was seen (mark_whats_new_seen); this component only
 *        displays the answer. It asks once per mount — the dashboard window
 *        lives for the whole run, and bootstrap opens it after an update.
 * WHERE: Mounted once by Dashboard.tsx, above every route.
 */

import { useState } from "react";
import { commands } from "@/lib/bindings";
import { useCommand, unwrapCommand } from "@/lib/ipc";
import { Sheet } from "@/components/global";
import { cn } from "@/lib/utils";
import { navigateTo } from "../../use-hash-route";
import { ReleaseNotes } from "./ReleaseNotes";

const BUTTON = "h-[var(--control-height)] rounded-input px-4 text-body transition-colors";

export function WhatsNewSheet({ changelogRoute }: { changelogRoute: string | null }) {
  const whatsNew = useCommand(commands.getWhatsNew, []);
  const [dismissed, setDismissed] = useState(false);
  const data = whatsNew.data;

  const close = (): void => {
    setDismissed(true);
    void unwrapCommand(commands.markWhatsNewSeen);
  };

  if (!data || dismissed) return null;
  const single = data.releases.length === 1;

  return (
    <Sheet
      open
      onClose={close}
      title={`What's new in Murmur ${data.current_version}`}
      description="Here is what changed since you last looked."
      footer={
        <>
          {changelogRoute ? (
            <button
              type="button"
              className={cn(BUTTON, "hairline bg-sunken text-text-primary hover:bg-sunken-strong")}
              onClick={() => {
                close();
                navigateTo(changelogRoute);
              }}
            >
              See all versions
            </button>
          ) : null}
          <button
            type="button"
            className={cn(BUTTON, "bg-text-primary font-medium text-opaque-elevated hover:opacity-90")}
            onClick={close}
          >
            Got it
          </button>
        </>
      }
    >
      <div className="flex flex-col gap-6">
        {data.releases.map((release) => (
          <ReleaseNotes
            key={release.version}
            release={release}
            currentVersion={data.current_version}
            hideHeading={single}
          />
        ))}
      </div>
    </Sheet>
  );
}
