// AGENTS.md names this component `MiniChat.tsx`; the user-facing file is
// `PinnedChatCard.tsx`. This module re-exports it so both import paths work.
export { PinnedChatCard as MiniChat, PinnedChatCard } from "./PinnedChatCard";
export type { PinnedChatCardProps as MiniChatProps } from "./PinnedChatCard";
