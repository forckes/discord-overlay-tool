import { useState, type ReactNode } from "react";
import type {
  ChatMessage,
  MediaAttachment,
  MessageBadges as MessageBadgesPayload,
} from "../lib/tauri-bridge";

/** Local 24 h `HH:MM` (Phase 5 contract). */
export function formatMessageTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return `${hours}:${minutes}`;
}

export function isImageLike(item: MediaAttachment): boolean {
  return item.kind === "image" || item.kind === "gif";
}

export function attachmentChipLabel(item: MediaAttachment): string {
  switch (item.kind) {
    case "gif":
      return "GIF";
    case "image":
      return "IMG";
    case "video":
      return "VIDEO";
    case "file":
      return "FILE";
  }
}

/**
 * Discord custom emoji renderer. Only the exact custom emoji token syntax is
 * interpreted; Unicode emoji and all other message text remain plain text.
 */
export function RichMessageText({
  text,
  className = "",
}: {
  text: string;
  className?: string;
}) {
  const tokenPattern = /<(a?):([a-zA-Z0-9_]+):(\d+)>/g;
  const nodes: ReactNode[] = [];
  let cursor = 0;
  let match: RegExpExecArray | null;

  while ((match = tokenPattern.exec(text)) !== null) {
    const [token, animated, name, id] = match;
    if (match.index > cursor) nodes.push(text.slice(cursor, match.index));
    const ext = animated ? "gif" : "png";
    nodes.push(
      <img
        key={`emoji-${match.index}-${id}`}
        src={`https://cdn.discordapp.com/emojis/${id}.${ext}?size=32`}
        alt={`:${name}:`}
        title={`:${name}:`}
        loading="lazy"
        referrerPolicy="no-referrer"
        draggable={false}
        className="mx-0.5 inline-block h-4 w-4 align-text-bottom object-contain"
        onError={(event) => {
          event.currentTarget.hidden = true;
        }}
      />,
    );
    cursor = match.index + token.length;
  }

  if (cursor < text.length) nodes.push(text.slice(cursor));

  return (
    <span className={`whitespace-pre-wrap break-words leading-snug ${className}`}>
      {nodes.length > 0 ? nodes : "\u00a0"}
    </span>
  );
}

/** Hide the raw source URL when its embedded media is rendered as a preview. */
export function visibleMessageText(message: ChatMessage): string {
  let text = message.content || message.singleLine;
  if (message.media.length === 0) return text;

  text = text.replace(/https?:\/\/(?:www\.)?(?:tenor\.com|giphy\.com)\/[^\s<>]+/gi, "");
  for (const media of message.media) {
    for (const url of [media.url, media.thumbnailUrl]) {
      if (url) text = text.split(url).join("");
    }
  }
  return text.replace(/[ \t]{2,}/g, " ").replace(/[ \t]+$/gm, "");
}

/**
 * Full-color attachment renderer, including autoplaying looping video embeds.
 * Previews keep their full aspect ratio (`object-contain`, `max-h-44`) so
 * nothing is ever top/bottom cropped; `onMediaLoad` lets scrollers re-pin to
 * the bottom once the real media dimensions are known.
 */
export function AttachmentPreview({
  item,
  onMediaLoad,
}: {
  item: MediaAttachment;
  onMediaLoad?: () => void;
}) {
  const [failed, setFailed] = useState(false);
  const isVideo =
    item.kind === "video" || /\.(?:mp4|webm)(?:[?#]|$)/i.test(item.url);
  const frameClass =
    "mt-1 max-h-36 w-auto max-w-full rounded border border-zinc-800 object-contain";

  if (failed || !item.url) {
    return (
      <span className="inline-flex h-5 items-center rounded-sm border border-zinc-800 bg-zinc-900/70 px-1 text-[8px] uppercase tracking-wider text-zinc-300">
        [MEDIA]
      </span>
    );
  }

  if (isVideo) {
    return (
      <video
        src={item.url}
        autoPlay
        loop
        muted
        playsInline
        preload="metadata"
        aria-label={item.filename ?? "Video attachment"}
        onLoadedMetadata={() => onMediaLoad?.()}
        onError={() => setFailed(true)}
        className={frameClass}
      />
    );
  }

  if (isImageLike(item)) {
    return (
      <img
        src={item.url}
        alt={item.filename ?? (item.kind === "gif" ? "GIF attachment" : "Image attachment")}
        title={item.filename ?? undefined}
        loading="lazy"
        referrerPolicy="no-referrer"
        draggable={false}
        onLoad={() => onMediaLoad?.()}
        onError={() => setFailed(true)}
        className={frameClass}
      />
    );
  }

  return (
    <span className="inline-flex h-5 items-center rounded-sm border border-zinc-800 bg-zinc-900/70 px-1 text-[8px] uppercase tracking-wider text-zinc-300">
      [MEDIA]
    </span>
  );
}

/** Slightly larger full-color avatar with a clean initial-letter fallback. */
export function MessageAvatar({
  url,
  name,
  size,
}: {
  url: string | null;
  name: string;
  size: "sm" | "xs";
}) {
  const sizeClass =
    size === "xs"
      ? "h-[22px] w-[22px] text-[9px]"
      : "h-6 w-6 text-[10px]";
  if (url) {
    return (
      <img
        src={url}
        alt=""
        loading="lazy"
        referrerPolicy="no-referrer"
        draggable={false}
        className={`${sizeClass} shrink-0 rounded-full border border-zinc-800 bg-zinc-900 object-cover`}
      />
    );
  }
  const initial = name.trim().charAt(0).toUpperCase() || "?";
  return (
    <span
      aria-hidden="true"
      className={`${sizeClass} inline-flex shrink-0 items-center justify-center rounded-full border border-zinc-800 bg-zinc-800 font-mono font-semibold uppercase text-zinc-100`}
    >
      {initial}
    </span>
  );
}

/** Compact `[IMG]` / `[GIF]` monochrome badges. */
export function MediaBadges({ badges }: { badges: MessageBadgesPayload }) {
  if (!badges.hasImage && !badges.hasGif) return null;
  return (
    <span className="inline-flex shrink-0 items-center gap-0.5">
      {badges.hasGif && (
        <span className="rounded-sm border border-[#27272a] bg-zinc-900/70 px-0.5 text-[8px] leading-[10px] tracking-wider text-zinc-400">
          [GIF]
        </span>
      )}
      {badges.hasImage && (
        <span className="rounded-sm border border-[#27272a] bg-zinc-900/70 px-0.5 text-[8px] leading-[10px] tracking-wider text-zinc-400">
          [IMG]
        </span>
      )}
    </span>
  );
}
