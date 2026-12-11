/**
 * SOURCE OF TRUTH KEYWORDS: HelpArticlePage, help-article, onHelpLink,
 *   back-to-help
 * WHAT:  One Help article: a way back to the list, the title and summary, and
 *        the body rendered through MarkdownView.
 * WHY:   `help:<id>` links inside the body move between articles through the
 *        same hash route the list uses, so Back in the list and a link in an
 *        article cannot disagree about where an article lives.
 * WHERE: HelpView, when the route carries an article id.
 */

import { ChevronLeft } from "lucide-react";
import type { HelpArticle } from "@/lib/bindings";
import { MarkdownView, ScrollArea } from "@/components/global";

export interface HelpArticlePageProps {
  article: HelpArticle;
  onOpenArticle: (articleId: string) => void;
  onBack: () => void;
}

export function HelpArticlePage({ article, onOpenArticle, onBack }: HelpArticlePageProps) {
  return (
    <ScrollArea headerInset contentClassName="px-[var(--page-padding-x)] pb-8">
      <article className="flex flex-col gap-4">
        <button
          type="button"
          onClick={onBack}
          className="flex w-fit items-center gap-1 rounded-input text-caption text-text-secondary transition-colors hover:text-text-primary"
        >
          <ChevronLeft className="size-4" />
          All help
        </button>
        <header className="flex flex-col gap-1" dir="auto">
          <h2 className="text-title text-text-primary">{article.title}</h2>
          <p className="text-body text-text-secondary">{article.summary}</p>
        </header>
        <MarkdownView blocks={article.body} onHelpLink={onOpenArticle} />
      </article>
    </ScrollArea>
  );
}
