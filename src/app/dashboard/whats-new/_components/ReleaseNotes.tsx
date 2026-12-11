/**
 * SOURCE OF TRUTH KEYWORDS: ReleaseNotes, ReleaseNotesProps, release-card,
 *   changelog-release, this-version-badge
 * WHAT:  One changelog release: "Version x.y.z", its date, a "This version"
 *        badge when it is the running one, and its Added / Changed / Fixed
 *        sections rendered through MarkdownView.
 * WHY:   The page and the one-time sheet show releases identically, so the
 *        layout exists once. Section titles come from CHANGELOG.md as written.
 * WHERE: WhatsNewView and WhatsNewSheet in app/dashboard/whats-new.
 */

import type { ChangelogRelease } from "@/lib/bindings";
import { MarkdownView } from "@/components/global";

export interface ReleaseNotesProps {
  release: ChangelogRelease;
  /** The running version, to mark it. */
  currentVersion: string;
  /** Hide the version heading (the sheet already names it). */
  hideHeading?: boolean;
}

export function ReleaseNotes({ release, currentVersion, hideHeading }: ReleaseNotesProps) {
  return (
    <section className="flex flex-col gap-3">
      {hideHeading ? null : (
        <header className="flex items-baseline gap-2">
          <h2 className="text-heading text-text-primary">Version {release.version}</h2>
          {release.version === currentVersion ? (
            <span className="rounded-pill bg-accent-soft px-2 text-caption text-accent">This version</span>
          ) : null}
          {release.date ? <span className="text-caption text-text-tertiary">{release.date}</span> : null}
        </header>
      )}
      {release.sections.map((section) => (
        <div key={section.title} className="flex flex-col gap-2">
          {section.title ? <h3 className="text-label text-text-tertiary">{section.title}</h3> : null}
          <MarkdownView blocks={section.body} />
        </div>
      ))}
    </section>
  );
}
