/**
 * SOURCE OF TRUTH KEYWORDS: HelpView, help-route, getHelpCenter, searchHelp,
 *   help-search, help-center-page
 * WHAT:  The Help page. Without an article id in the route: every article in
 *        page order, searchable. With one (`#/help/<id>`): that article.
 * WHY:   Rust owns the articles, their order and the search ranking — this
 *        page shows get_help_center and, while there is a query, search_help.
 *        Search is handed to the server through DataList (no `matches`), and
 *        debounced by --search-debounce exactly like History. The article id
 *        lives in the URL hash so an error's "How to fix" (open_help), the
 *        menu bar item and `help:` links all deep-link the same way.
 * WHERE: Routed from the registry's Help nav entry by Dashboard.tsx, which
 *        passes the route so this page never hardcodes it.
 */

import { useEffect, useMemo, useState } from "react";
import { commands, type HelpArticle, type HelpCenter, type HelpSection } from "@/lib/bindings";
import { useCommand } from "@/lib/ipc";
import { readDurationMs } from "@/lib/motion";
import { DataList, EmptyState } from "@/components/global";
import { ViewState } from "../_components/ViewState";
import { navigateTo } from "../use-hash-route";
import { HelpArticleRow } from "./_components/HelpArticleRow";
import { HelpArticlePage } from "./_components/HelpArticlePage";

export interface HelpViewProps {
  /** This page's route, from the registry. */
  route: string;
  /** The article to show, from the route's section; null for the list. */
  articleId: string | null;
}

export function HelpView({ route, articleId }: HelpViewProps) {
  const center = useCommand(commands.getHelpCenter, []);

  return (
    <ViewState state={center} onRetry={center.reload}>
      {(data) => {
        const article = articleId ? findArticle(data, articleId) : null;
        return article ? (
          <HelpArticlePage
            article={article}
            onOpenArticle={(id) => navigateTo(route, id)}
            onBack={() => navigateTo(route)}
          />
        ) : (
          <HelpIndex center={data} onOpen={(id) => navigateTo(route, id)} />
        );
      }}
    </ViewState>
  );
}

function findArticle(center: HelpCenter, id: string): HelpArticle | null {
  for (const group of center.sections) {
    const found = group.articles.find((article) => article.id === id);
    if (found) return found;
  }
  return null;
}

function HelpIndex({ center, onOpen }: { center: HelpCenter; onOpen: (articleId: string) => void }) {
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");

  useEffect(() => {
    const handle = window.setTimeout(() => setQuery(input.trim()), readDurationMs("--search-debounce"));
    return () => window.clearTimeout(handle);
  }, [input]);

  const results = useCommand(() => commands.searchHelp({ query }), [query]);
  const all = useMemo(() => center.sections.flatMap((group) => group.articles), [center]);
  const sectionTitles = useMemo(
    () => new Map<HelpSection, string>(center.sections.map((group) => [group.section, group.title])),
    [center],
  );
  const items = query.length > 0 ? (results.data ?? []) : all;

  return (
    <section className="flex h-full min-h-0 flex-col pt-[var(--page-header-height)]">
      <DataList
        label="Help articles"
        items={items}
        getKey={(article) => article.id}
        onActivate={(article) => onOpen(article.id)}
        renderRow={({ item }) => (
          // A single click opens (DataList alone activates on double-click);
          // out of the tab order so ⏎ on the active row stays the keyboard path.
          <button
            type="button"
            tabIndex={-1}
            onClick={() => onOpen(item.id)}
            className="flex w-full min-w-0 text-start"
          >
            <HelpArticleRow article={item} sectionTitle={sectionTitles.get(item.section) ?? null} />
          </button>
        )}
        search={{ query: input, onQueryChange: setInput, placeholder: "Search help" }}
        empty={<EmptyState headline="No help articles" description="This build has no help bundled." />}
        noResults={
          results.loading ? null : (
            <EmptyState headline="Nothing matches that" description="Try fewer or different words." />
          )
        }
      />
    </section>
  );
}
