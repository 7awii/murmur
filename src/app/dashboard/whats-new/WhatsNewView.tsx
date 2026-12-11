/**
 * SOURCE OF TRUTH KEYWORDS: WhatsNewView, whats-new-route, getChangelog,
 *   changelog-page
 * WHAT:  The What's new page: the running version's notes first, then every
 *        older release, newest first.
 * WHY:   Everything comes from get_changelog — the bundled CHANGELOG.md and the
 *        running version from the one app_version owner — so this page holds
 *        no version string and no notes of its own.
 * WHERE: Routed from the registry's Changelog nav entry by Dashboard.tsx.
 */

import { commands } from "@/lib/bindings";
import { useCommand } from "@/lib/ipc";
import { EmptyState, ScrollArea } from "@/components/global";
import { ViewState } from "../_components/ViewState";
import { ReleaseNotes } from "./_components/ReleaseNotes";

export function WhatsNewView() {
  const changelog = useCommand(commands.getChangelog, []);

  return (
    <ScrollArea headerInset contentClassName="px-[var(--page-padding-x)] pb-8">
      <ViewState state={changelog} onRetry={changelog.reload}>
        {(data) =>
          data.releases.length === 0 ? (
            <EmptyState
              headline={`Murmur ${data.current_version}`}
              description="There are no release notes for this build."
            />
          ) : (
            <div className="flex flex-col gap-8">
              {data.releases.map((release) => (
                <ReleaseNotes key={release.version} release={release} currentVersion={data.current_version} />
              ))}
            </div>
          )
        }
      </ViewState>
    </ScrollArea>
  );
}
