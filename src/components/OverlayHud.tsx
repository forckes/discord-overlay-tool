import type {
  AccessibilityStatus,
  CommandAction,
  CommandModeState,
  DiscordVoiceState,
  GuildChannelsView,
  HookStatus,
  MessageSendError,
  MessageSendResultPayload,
  MessageToast as MessageToastPayload,
  MiniChatView,
  PinnedChatHeightPreset,
  TextInputMode,
} from "../lib/tauri-bridge";
import type { ChatScrollRequest } from "../hooks/useOverlayBridge";
import { CommandDrawer } from "./CommandDrawer";
import { MessageToast } from "./MessageToast";
import { MicroPill } from "./MicroPill";
import { PinnedChatCard } from "./PinnedChatCard";
import { StatusBanner } from "./StatusBanner";
import { VoiceParticipantsBar } from "./VoiceParticipantsBar";

export interface OverlayHudProps {
  commandMode: CommandModeState;
  channels: GuildChannelsView;
  discord: DiscordVoiceState;
  hudVisible: boolean;
  hookStatus: HookStatus;
  accessibility: AccessibilityStatus;
  progress: number;
  toast: MessageToastPayload | null;
  toastProgress: number;
  miniChat: MiniChatView;
  pinnedChatVisible: boolean;
  textInput: TextInputMode;
  textInputWindowFocused: boolean;
  lastSendResult: MessageSendResultPayload | null;
  lastAction: CommandAction | null;
  chatScroll: ChatScrollRequest | null;
  pinnedChatHeightPreset: PinnedChatHeightPreset;
}

function sendErrorFor(
  channelId: string | null,
  result: MessageSendResultPayload | null,
): MessageSendError | null {
  if (channelId === null || result === null || result.ok) return null;
  if (result.channelId !== channelId) return null;
  return result.error;
}

/**
 * Transparent, click-through overlay root, restored to the compact 240 px
 * (`w-60`) HUD width. Micro-Pill, active-speaker strip, Message Toast, Pinned
 * Mini-Chat and Command Drawer all share that 240 px column.
 *
 * Vertical order: Micro-Pill → active-speaker strip → Message Toast → Pinned
 * Mini-Chat → Command Drawer. Everything is `pointer-events-none` except the
 * settings chip (hover-gated) and the ReplyInput rendered only during Text
 * Input Mode, when Rust has already disabled click-through and granted OS
 * focus.
 */
export function OverlayHud({
  commandMode,
  channels,
  discord,
  hudVisible,
  hookStatus,
  accessibility,
  progress,
  toast,
  toastProgress,
  miniChat,
  pinnedChatVisible,
  textInput,
  textInputWindowFocused,
  lastSendResult,
  lastAction,
  chatScroll,
  pinnedChatHeightPreset,
}: OverlayHudProps) {
  if (!hudVisible) return null;

  const toastSendError = toast
    ? sendErrorFor(toast.message.channelId, lastSendResult)
    : null;

  return (
    <div className="flex h-screen w-60 flex-col items-end gap-1.5 overflow-hidden bg-transparent select-none">
      <StatusBanner hookStatus={hookStatus} accessibility={accessibility} />
      <MicroPill discord={discord} />
      {discord.connection.state === "connected" && discord.channel !== null && (
        <VoiceParticipantsBar participants={discord.voiceParticipants} />
      )}
      {toast && (
        <MessageToast
          toast={toast}
          progress={toastProgress}
          textInput={textInput}
          windowFocused={textInputWindowFocused}
          sendError={toastSendError}
        />
      )}
      {pinnedChatVisible && (
        <PinnedChatCard
          chat={miniChat}
          textInput={textInput}
          windowFocused={textInputWindowFocused}
          sendResult={lastSendResult}
          scrollRequest={chatScroll}
          heightPreset={pinnedChatHeightPreset}
        />
      )}
      {commandMode.active && (
        <CommandDrawer
          progress={progress}
          channelsExpanded={commandMode.channelsExpanded}
          channels={channels}
          activeChannelId={discord.channel?.id ?? null}
          toast={toast}
          miniChat={miniChat}
          lastAction={lastAction}
        />
      )}
    </div>
  );
}
