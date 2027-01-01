import { useState } from "react";
import { MessageSquareReply } from "lucide-react";
import type {
  MessageSendError,
  MessageToast as MessageToastPayload,
  TextInputMode,
} from "../lib/tauri-bridge";
import { ReplyInput } from "./ReplyInput";
import {
  AttachmentPreview,
  MessageAvatar,
  MediaBadges,
  formatMessageTime,
  RichMessageText,
  visibleMessageText,
} from "./message-utils";

export interface MessageToastProps {
  toast: MessageToastPayload;
  /** 1 → 0 over the collapsed auto-dismiss window; 0 while expanded. */
  progress: number;
  textInput: TextInputMode;
  windowFocused: boolean;
  sendError: MessageSendError | null;
}

function toastContextLabel(toast: MessageToastPayload): string {
  if (toast.channelName) return `#${toast.channelName}`;
  if (toast.guildName) return toast.guildName;
  return toast.message.isDm ? "DM" : "";
}

/**
 * Fixed 240 px full-color notification card. Both collapsed and expanded views
 * wrap full message text and render Discord custom emoji inline. GIF attachments
 * use their original/thumbnail URL as an ordinary image source, so animated GIF
 * previews play in the browser. Text and unclipped media share the internal
 * scroll area so tall previews stay fully reachable and are never cropped.
 */
export function MessageToast({
  toast,
  progress,
  textInput,
  windowFocused,
  sendError,
}: MessageToastProps) {
  const [localError, setLocalError] = useState<string | null>(null);
  const { message, expanded, replyAllowed } = toast;
  const time = formatMessageTime(message.timestampMs);
  const contextLabel = toastContextLabel(toast);
  const errorText = localError ?? sendError?.message ?? null;
  const replyTargeted =
    textInput.target === "toastReply" &&
    textInput.channelId === message.channelId &&
    textInput.messageId === message.id;
  const media = message.media.slice(0, 3);
  const bodyText = visibleMessageText(message);

  const header = (
    <header className="flex min-h-7 shrink-0 items-center gap-1.5 px-2 py-1">
      <MessageAvatar
        url={message.authorAvatarUrl}
        name={message.authorName}
        size="sm"
      />
      <span
        className="max-w-[84px] shrink-0 truncate text-[10px] font-semibold text-zinc-100"
        title={message.authorName}
      >
        {message.authorName}
      </span>
      <time className="shrink-0 text-[9px] leading-none tabular-nums text-zinc-500">
        {time}
      </time>
      {contextLabel && (
        <span
          className="min-w-0 flex-1 truncate text-[9px] leading-none text-zinc-500"
          title={contextLabel}
        >
          {contextLabel}
        </span>
      )}
      <span className="ml-auto">
        <MediaBadges badges={message.badges} />
      </span>
    </header>
  );

  const messageBody = (
    <div
      className={`hud-scroll overflow-y-auto px-2 text-[10px] text-zinc-200 ${
        expanded ? "max-h-32" : "max-h-14"
      }`}
    >
      <RichMessageText text={bodyText} />
      {media.length > 0 && (
        <div className="flex flex-col items-start gap-1 pb-1">
          {media.map((item) => (
            <AttachmentPreview key={item.id} item={item} />
          ))}
        </div>
      )}
    </div>
  );

  if (expanded) {
    return (
      <article
        aria-label="Message notification (expanded)"
        className="pointer-events-none flex max-h-52 w-60 shrink-0 origin-top-right animate-panel-in flex-col overflow-hidden rounded-md border border-zinc-600 bg-[#09090b] font-mono shadow-none"
      >
        {header}
        <div className="min-h-0 flex-1">{messageBody}</div>
        <div className="mt-1 flex shrink-0 flex-col gap-0.5 px-2 pb-1.5">
          {errorText !== null && (
            <p className="break-words text-[9px] leading-snug text-zinc-400" title={errorText}>
              {errorText}
            </p>
          )}
          {replyAllowed ? (
            replyTargeted ? (
              <ReplyInput
                channelId={message.channelId}
                replyTo={message.id}
                placeholder={
                  contextLabel
                    ? `Send message in ${contextLabel}...`
                    : "Send message..."
                }
                windowFocused={windowFocused}
                invalid={errorText !== null}
                onError={setLocalError}
              />
            ) : (
              <p className="flex items-center gap-1 text-[9px] leading-none text-zinc-500">
                <MessageSquareReply size={9} aria-hidden="true" />
                Enter to send
              </p>
            )
          ) : (
            <p className="text-[9px] leading-none text-zinc-600">
              Reply unavailable for this message
            </p>
          )}
        </div>
      </article>
    );
  }

  const clamped = Math.min(1, Math.max(0, progress));
  const fillClass = clamped <= 0.2 ? "bg-zinc-500" : "bg-zinc-300";
  const title = [contextLabel, message.content].filter(Boolean).join(" · ");

  return (
    <article
      aria-label="New message notification"
      title={title || undefined}
      className="pointer-events-none flex max-h-36 w-60 shrink-0 flex-col overflow-hidden rounded-md border border-[#27272a] bg-[#09090b] font-mono shadow-none"
    >
      {header}
      {messageBody}
      <div
        role="progressbar"
        aria-label="Auto-dismiss countdown"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(clamped * 100)}
        className="mt-1 h-[5px] w-full shrink-0 overflow-hidden bg-zinc-900"
      >
        <div
          className={`h-full transition-[width,background-color] duration-100 ease-linear ${fillClass}`}
          style={{ width: `${clamped * 100}%` }}
        />
      </div>
    </article>
  );
}
