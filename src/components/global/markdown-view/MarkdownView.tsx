/**
 * SOURCE OF TRUTH KEYWORDS: MarkdownView, MarkdownViewProps, MarkdownInlines,
 *   CALLOUT_STYLE, onHelpLink, markdown-renderer, rtl-markdown
 * WHAT:  Renders a parsed Markdown document (MarkdownBlock[] from the generated
 *        bindings) as themed React elements: headings, paragraphs, lists, code,
 *        callouts, quotes, rules, and links.
 * WHY:   The parsing happens once in Rust (content/markdown) — this component
 *        never sees Markdown source and never sets HTML, so nothing in a
 *        document can become markup or script. Links arrive pre-vetted: an
 *        EXTERNAL one opens in the system browser through the opener plugin
 *        (never inside the webview), a HELP one is handed to `onHelpLink` so the
 *        host decides how to navigate. Every block carries dir="auto", so an
 *        Arabic paragraph lays out right-to-left on its own, and spacing uses
 *        logical (start/end) utilities so lists and callouts mirror with it.
 *        Code is always left-to-right.
 * WHERE: Used by the What's new page and sheet, and the Help page. Later: the
 *        notes preview. Exported through components/global/index.ts.
 */

import type { ReactNode } from "react";
import { CircleAlert, Info, Lightbulb, TriangleAlert } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { cn } from "@/lib/utils";
import type { CalloutTone, MarkdownBlock, MarkdownInline } from "@/lib/bindings";

export interface MarkdownViewProps {
  blocks: readonly MarkdownBlock[];
  /** Called for `help:<id>` links. Without it they render as plain text. */
  onHelpLink?: (articleId: string) => void;
  className?: string;
}

const CALLOUT_STYLE: Readonly<Record<CalloutTone, { label: string; className: string; icon: ReactNode }>> = {
  TIP: { label: "Tip", className: "bg-accent-soft", icon: <Lightbulb className="size-4 text-accent" /> },
  NOTE: { label: "Note", className: "bg-sunken", icon: <Info className="size-4 text-text-secondary" /> },
  IMPORTANT: {
    label: "Important",
    className: "bg-warning-soft",
    icon: <CircleAlert className="size-4 text-warning" />,
  },
  WARNING: {
    label: "Warning",
    className: "bg-danger-soft",
    icon: <TriangleAlert className="size-4 text-danger" />,
  },
};

const HEADING_CLASS: Readonly<Record<number, string>> = {
  1: "text-title text-text-primary",
  2: "text-heading text-text-primary pt-2",
};
const MINOR_HEADING_CLASS = "text-label text-text-primary pt-1";

const LINK_CLASS = "text-accent underline-offset-2 hover:underline";

function MarkdownInlines({ runs, onHelpLink }: { runs: readonly MarkdownInline[]; onHelpLink?: (id: string) => void }) {
  return (
    <>
      {runs.map((run, index) => {
        switch (run.kind) {
          case "TEXT":
            return <span key={index}>{run.text}</span>;
          case "STRONG":
            return (
              <strong key={index} className="font-medium text-text-primary">
                <MarkdownInlines runs={run.children} onHelpLink={onHelpLink} />
              </strong>
            );
          case "EMPHASIS":
            return (
              <em key={index}>
                <MarkdownInlines runs={run.children} onHelpLink={onHelpLink} />
              </em>
            );
          case "CODE":
            return (
              <code key={index} dir="ltr" className="rounded-input bg-sunken px-1 font-mono text-mono">
                {run.text}
              </code>
            );
          case "LINK": {
            const label = <MarkdownInlines runs={run.children} onHelpLink={onHelpLink} />;
            const to = run.to;
            if (to.kind === "EXTERNAL") {
              return (
                <button key={index} type="button" className={LINK_CLASS} onClick={() => void openUrl(to.url)}>
                  {label}
                </button>
              );
            }
            return onHelpLink ? (
              <button key={index} type="button" className={LINK_CLASS} onClick={() => onHelpLink(to.article_id)}>
                {label}
              </button>
            ) : (
              <span key={index}>{label}</span>
            );
          }
        }
      })}
    </>
  );
}

function Block({ block, onHelpLink }: { block: MarkdownBlock; onHelpLink?: (id: string) => void }) {
  switch (block.kind) {
    case "HEADING": {
      const Tag = (["h1", "h2", "h3", "h4", "h5", "h6"] as const)[Math.min(Math.max(block.level, 1), 6) - 1];
      return (
        <Tag dir="auto" className={HEADING_CLASS[block.level] ?? MINOR_HEADING_CLASS}>
          <MarkdownInlines runs={block.children} onHelpLink={onHelpLink} />
        </Tag>
      );
    }
    case "PARAGRAPH":
      return (
        <p dir="auto">
          <MarkdownInlines runs={block.children} onHelpLink={onHelpLink} />
        </p>
      );
    case "LIST": {
      const items = block.items.map((item, index) => (
        <li key={index} dir="auto" className="ps-1">
          <MarkdownInlines runs={item} onHelpLink={onHelpLink} />
        </li>
      ));
      return block.ordered ? (
        <ol dir="auto" start={block.start} className="flex list-decimal flex-col gap-1 ps-5">
          {items}
        </ol>
      ) : (
        <ul dir="auto" className="flex list-disc flex-col gap-1 ps-5">
          {items}
        </ul>
      );
    }
    case "CODE_BLOCK":
      return (
        <pre dir="ltr" className="overflow-x-auto rounded-input bg-sunken p-3 font-mono text-mono text-text-primary">
          <code>{block.code}</code>
        </pre>
      );
    case "CALLOUT": {
      const style = CALLOUT_STYLE[block.tone];
      return (
        <aside dir="auto" aria-label={style.label} className={cn("flex gap-2 rounded-card p-3", style.className)}>
          <span className="shrink-0 pt-0.5">{style.icon}</span>
          <div className="flex min-w-0 flex-col gap-2 text-text-primary">
            <Blocks blocks={block.children} onHelpLink={onHelpLink} />
          </div>
        </aside>
      );
    }
    case "QUOTE":
      return (
        <blockquote dir="auto" className="hairline rounded-card px-3 py-2 text-text-secondary">
          <Blocks blocks={block.children} onHelpLink={onHelpLink} />
        </blockquote>
      );
    case "RULE":
      return <hr className="border-hairline" />;
  }
}

function Blocks({ blocks, onHelpLink }: { blocks: readonly MarkdownBlock[]; onHelpLink?: (id: string) => void }) {
  return (
    <>
      {blocks.map((block, index) => (
        <Block key={index} block={block} onHelpLink={onHelpLink} />
      ))}
    </>
  );
}

export function MarkdownView({ blocks, onHelpLink, className }: MarkdownViewProps) {
  return (
    <div className={cn("flex flex-col gap-3 text-body text-text-secondary", className)}>
      <Blocks blocks={blocks} onHelpLink={onHelpLink} />
    </div>
  );
}
