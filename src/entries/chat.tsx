/**
 * SOURCE OF TRUTH KEYWORDS: chat-entry, ChatEntry, createRoot, chat.html
 * WHAT:  The chat window's entry point. Mounts <Chat /> and nothing else.
 * WHY:   Its own Vite entry so the floating chat loads only its own code.
 * WHERE: Loaded by chat.html, opened by the overlay owner (overlay.rs).
 */

import { createRoot } from "react-dom/client";
import { Chat } from "@/app/chat/Chat";
import "@/styles/global.css";

const container = document.getElementById("root");
if (!container) throw new Error("chat.html is missing its #root element.");

createRoot(container).render(<Chat />);
