/**
 * SOURCE OF TRUTH KEYWORDS: bubble-entry, BubbleEntry, createRoot, bubble.html
 * WHAT:  The bubble window's entry point. Mounts <Bubble /> and nothing else.
 * WHY:   Its own Vite entry so the always-on overlay loads only its own code.
 * WHERE: Loaded by bubble.html, opened by the overlay owner (overlay.rs).
 */

import { createRoot } from "react-dom/client";
import { Bubble } from "@/app/bubble/Bubble";
import "@/styles/global.css";

const container = document.getElementById("root");
if (!container) throw new Error("bubble.html is missing its #root element.");

createRoot(container).render(<Bubble />);
