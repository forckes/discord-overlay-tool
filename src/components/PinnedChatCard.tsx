import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Pin } from "lucide-react";
import {
  CHAT_SCROLL_STEP_PX,
  MINI_CHAT_VISIBLE_MESSAGES,
  type ChatMessage,
  type MessageSendResultPayload,
  type MiniChatView,
  type PinnedChatHeightPreset,
  type TextInputMode,
} from "../lib/tauri-bridge";
import { formatChord } from "../lib/keybind-format";
import type { ChatScrollRequest } from "../hooks/useOverlayBridge";
import { ReplyInput } from "./ReplyInput";
import {
  AttachmentPreview,
  MessageAvatar,
  formatMessageTime,
  RichMessageText,
  visibleMessageText,
} from "./message-utils";

export interface PinnedChatCardProps {
  chat: MiniChatView;
  textInput: TextInputMode;
  windowFocused: boolean;
  sendResult: MessageSendResultPayload | null;
  /** Incremental scroll request from Command Mode keys or direct hotkeys. */
  scrollRequest?: ChatScrollRequest | null;
  /** Height tier: compact / standard (1.5x, default) / tall. */
  heightPreset?: PinnedChatHeightPreset;
}

/**
 * Fixed card heights per tier. `standard` is 1.5x the legacy 112 px card
 * (feed grows to ~120 px); `compact` ~112 px and `tall` ~216 px (capped so the
 * overlay never becomes overly tall). The feed fills the remaining space and
 * scrolls in 72 px steps.
 */
const HEIGHT_CLASS: Record<PinnedChatHeightPreset, string> = {
  compact: "h-[112px]",
  standard: "h-[168px]",
  tall: "h-[216px]",
};

function ChatRow({
  message,
  onMediaLoad,
}: {
  message: ChatMessage;
  onMediaLoad: () => void;
}) {
  const stateClass = message.failed
    ? "opacity-60"
    : message.pending
      ? "opacity-60"
      : "";
  const body = visibleMessageText(message);

  return (
    <article
      className={`flex shrink-0 items-start gap-1.5 border-b border-zinc-900/80 py-1 last:border-b-0 ${stateClass}`}
    >
      <MessageAvatar
        url={message.authorAvatarUrl}
        name={message.authorName}
        size="xs"
      />
      <div className="min-w-0 flex-1">
        <header className="flex min-w-0 items-baseline gap-1">
          <span
            className="min-w-0 truncate text-[9px] font-semibold leading-none text-zinc-200"
            title={message.authorName}
          >
            {message.authorName}
          </span>
          <time className="shrink-0 text-[8px] leading-none tabular-nums text-zinc-600">
            {formatMessageTime(message.timestampMs)}
          </time>
          {message.pending && (
            <span className="shrink-0 text-[8px] leading-none text-zinc-600">sending</span>
          )}
          {message.failed && (
            <span className="shrink-0 text-[8px] leading-none text-zinc-400">failed</span>
          )}
        </header>
        <RichMessageText
          text={body}
          className="block text-[10px] text-zinc-300"
        />
        {message.media.length > 0 && (
          <div className="mt-0.5 flex max-w-full flex-wrap items-start gap-1">
            {message.media.slice(0, 3).map((item) => (
              <AttachmentPreview
                key={item.id}
                item={item}
                onMediaLoad={onMediaLoad}
              />
            ))}
          </div>
        )}
      </div>
    </article>
  );
}

/**
 * Fixed 240 px pinned mini-chat (height from `heightPreset`). Its header
 * carries the compact send hint
 * (`<DirectBind> | T` when a direct send hotkey is bound, otherwise `T`); no
 * separate footer consumes message-feed height. The newest messages are pinned
 * to the bottom inside a hidden-scrollbar feed (`overflow-y-auto hud-scroll`).
 * Auto-follow pauses while the user is scrolled up and re-arms when they scroll
 * back to the bottom or send a message. Command Mode `PageUp`/`PageDown` and
 * the direct scroll hotkeys move the feed in ~72 px steps.
 */
export function PinnedChatCard({
  chat,
  textInput,
  windowFocused,
  sendResult,
  scrollRequest = null,
  heightPreset = "standard",
}: PinnedChatCardProps) {
  const [localError, setLocalError] = useState<string | null>(null);
  const feedRef = useRef<HTMLDivElement>(null);
  const followRef = useRef(true);
  const lastMessageIdRef = useRef<string | null>(null);
  const prevChannelIdRef = useRef<string | null>(chat.channelId);
  const { channelId, unavailable } = chat;
  const replyActive =
    textInput.target === "miniChatReply" && textInput.channelId === channelId;

  useEffect(() => {
    setLocalError(null);
  }, [channelId, textInput]);

  // Channel switch or entering reply mode re-arms follow and jumps to bottom.
  useLayoutEffect(() => {
    const channelChanged = prevChannelIdRef.current !== channelId;
    prevChannelIdRef.current = channelId;
    if (!channelChanged && !replyActive) return;
    followRef.current = true;
    const feed = feedRef.current;
    if (feed) feed.scrollTop = feed.scrollHeight;
  }, [channelId, replyActive]);

  // New messages: an optimistic own/pending send re-arms follow; otherwise we
  // only pin to the bottom while the user has not scrolled up.
  useLayoutEffect(() => {
    const messages = chat.messages;
    const last = messages.length > 0 ? messages[messages.length - 1] : null;
    const lastId = last ? last.id : null;
    if (last && last.id !== lastMessageIdRef.current && (last.pending || last.isOwn)) {
      followRef.current = true;
    }
    lastMessageIdRef.current = lastId;
    if (!followRef.current) return;
    const feed = feedRef.current;
    if (feed) feed.scrollTop = feed.scrollHeight;
  }, [chat.messages]);

  // Incremental step scrolling shared by Command Mode keys and direct hotkeys.
  const scrollSeq = scrollRequest?.seq ?? null;
  useEffect(() => {
    if (scrollRequest === null || scrollRequest === undefined) return;
    const feed = feedRef.current;
    if (!feed) return;
    const delta =
      scrollRequest.direction === "up"
        ? -CHAT_SCROLL_STEP_PX
        : CHAT_SCROLL_STEP_PX;
    feed.scrollBy({ top: delta, behavior: "smooth" });
    // `scrollSeq` is the retrigger key; the direction rides along each request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scrollSeq]);

  if (channelId === null) return null;
  if (unavailable !== null && unavailable.state === "notPinned") return null;

  const messages = chat.messages.slice(-MINI_CHAT_VISIBLE_MESSAGES);

  const pinToBottom = () => {
    if (!followRef.current) return;
    const feed = feedRef.current;
    if (feed) feed.scrollTop = feed.scrollHeight;
  };

  const handleFeedScroll = () => {
    const feed = feedRef.current;
    if (!feed) return;
    followRef.current =
      feed.scrollHeight - feed.scrollTop - feed.clientHeight <= 8;
  };

  const sendError =
    chat.lastSendError ??
    (sendResult !== null &&
    !sendResult.ok &&
    sendResult.channelId === channelId
      ? sendResult.error
      : null);
  const errorText = localError ?? sendError?.message ?? null;

  const title = chat.isDm
    ? "Direct message"
    : chat.channelName
      ? `#${chat.channelName}`
      : `${channelId}`;
  const headerTitle = chat.guildName ? `${title} · ${chat.guildName}` : title;

  const directSendChord = chat.directSendChord ?? null;
  const sendHint = directSendChord ? `${formatChord(directSendChord)} | T` : "T";
  const sendHintTitle = directSendChord
    ? `${formatChord(directSendChord)} sends · T replies in Command Mode`
    : "T replies in Command Mode";

  let unavailableMessage: string | null = null;
  if (unavailable !== null) {
    switch (unavailable.state) {
      case "notConnected":
        unavailableMessage = "Discord offline — waiting for connection";
        break;
      case "streamUnavailable":
        unavailableMessage = `Stream unavailable · ${unavailable.reason}`;
        break;
    }
  }

  return (
    <aside
      aria-label="Pinned mini-chat"
      className={`pointer-events-none flex ${HEIGHT_CLASS[heightPreset]} w-60 shrink-0 animate-panel-in flex-col overflow-hidden rounded-md border border-[#27272a] bg-[#09090b] font-mono shadow-none`}
    >
      <header className="flex h-6 shrink-0 items-center gap-1 border-b border-[#27272a] px-1.5">
        <Pin size={10} className="shrink-0 text-zinc-500" aria-hidden="true" />
        <span
          className="min-w-0 flex-1 truncate text-[10px] leading-none text-zinc-200"
          title={headerTitle}
        >
          {chat.isDm ? "DM" : chat.channelName ? `#${chat.channelName}` : channelId}
        </span>
        <span
          className="ml-auto shrink-0 text-[8px] leading-none tracking-wider text-zinc-500"
          title={sendHintTitle}
        >
          {sendHint}
        </span>
      </header>

      {replyActive && (
        <div className="flex shrink-0 flex-col gap-0.5 border-b border-[#27272a] px-1.5 py-1">
          <ReplyInput
            channelId={channelId}
            placeholder="Send message..."
            windowFocused={windowFocused}
            invalid={errorText !== null}
            onError={setLocalError}
          />
          {errorText !== null && (
            <p className="break-words text-[8px] leading-snug text-zinc-400" title={errorText}>
              {errorText}
            </p>
          )}
        </div>
      )}

      <div
        ref={feedRef}
        aria-label="Recent messages"
        onScroll={handleFeedScroll}
        className="hud-scroll min-h-0 flex-1 overflow-y-auto px-1.5 py-1"
      >
        {unavailableMessage !== null ? (
          <p className="text-[9px] leading-snug text-zinc-500">{unavailableMessage}</p>
        ) : messages.length === 0 ? (
          <p className="text-[9px] leading-snug text-zinc-500">No messages yet</p>
        ) : (
          messages.map((message) => (
            <ChatRow
              key={message.id}
              message={message}
              onMediaLoad={pinToBottom}
            />
          ))
        )}
      </div>
    </aside>
  );
}
