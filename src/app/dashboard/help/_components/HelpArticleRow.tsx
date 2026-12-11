/**
 * SOURCE OF TRUTH KEYWORDS: HelpArticleRow, help-row, HelpArticle, sectionTitle
 * WHAT:  One Help list row: the article title, its section, and its one-line
 *        summary underneath.
 * WHY:   Two lines, like HistoryRow, because DataList's rows have a fixed
 *        height (--row-height). The section label stands in for a group
 *        heading: a virtualized list cannot render rows of another height.
 * WHERE: The renderRow slot of HelpView's DataList.
 */

import type { HelpArticle } from "@/lib/bindings";

export interface HelpArticleRowProps {
  article: HelpArticle;
  /** The section's title, from the HelpCenter Rust returned. */
  sectionTitle: string | null;
}

export function HelpArticleRow({ article, sectionTitle }: HelpArticleRowProps) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5" dir="auto">
      <div className="flex min-w-0 items-center gap-2">
        <span className="truncate text-body text-text-primary">{article.title}</span>
        {sectionTitle ? <span className="shrink-0 text-caption text-text-tertiary">{sectionTitle}</span> : null}
      </div>
      <span className="truncate text-caption text-text-tertiary">{article.summary}</span>
    </div>
  );
}
