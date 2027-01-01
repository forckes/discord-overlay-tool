import { useEffect, useState, type ReactNode } from "react";
import {
  AlertCircle,
  ArrowDown,
  ArrowUp,
  Bell,
  EyeOff,
  Hash,
  Pin,
  RefreshCw,
  RotateCcw,
  Settings,
  X,
} from "lucide-react";
import {
  closeSettingsWindow,
  TOAST_TIMEOUT_MAX_MS,
  TOAST_TIMEOUT_MIN_MS,
  type BotTokenSource,
  type CachedChannelOption,
  type ChannelListSource,
  type GuildChannelsView,
  type GuildSettingsSummary,
  type HotkeyMode,
  type KeybindAction,
  type KeybindMap,
  type KeyChord,
  type MessageSendError,
  type MiniChatView,
  type PresenceState,
  type PresenceStatus,
  type PinnedChatDisplayMode,
  type PinnedChatHeightPreset,
  type SendCapability,
  type SettingsPatch,
  type SettingsState,
} from "../lib/tauri-bridge";
import { useSettingsBridge } from "../hooks/useSettingsBridge";
import { KeybindRecorder } from "./KeybindRecorder";

const SMALL_BUTTON =
  "inline-flex items-center gap-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] leading-none text-zinc-200 transition-colors hover:border-zinc-500 hover:bg-zinc-800 hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-30 disabled:hover:border-[#27272a] disabled:hover:bg-zinc-900";

const ICON_BUTTON =
  "inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-sm border border-[#27272a] bg-zinc-900 text-zinc-300 transition-colors hover:border-zinc-500 hover:bg-zinc-800 hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-30 disabled:hover:border-[#27272a] disabled:hover:bg-zinc-900";

const SOURCE_LABEL: Record<ChannelListSource, string> = {
  live: "LIVE",
  cached: "CACHED",
  recent: "RECENT",
};

interface ModeOption {
  value: HotkeyMode;
  label: string;
  description: string;
}

const MODES: ReadonlyArray<ModeOption> = [
  {
    value: "command_sheet",
    label: "Command Sheet Only",
    description:
      "Sheet chords open the Command Sheet; direct hotkeys are off and M/D/S… only act while the sheet is open.",
  },
  {
    value: "direct_only",
    label: "Direct Hotkeys Only",
    description:
      "Direct hotkeys fire instantly without opening the sheet; the sheet chords are disabled.",
  },
  {
    value: "both",
    label: "Both",
    description:
      "Sheet chords open the Command Sheet and direct hotkeys fire at any time.",
  },
];

interface KeybindRowDef {
  action: KeybindAction;
  label: string;
  optional: boolean;
}

const HUD_SHEET_ROWS: ReadonlyArray<KeybindRowDef> = [
  { action: "openCommandSheet", label: "Open Command Sheet", optional: false },
  { action: "openChannelsSheet", label: "Open Channels Sheet", optional: false },
  { action: "toggleHud", label: "Toggle HUD", optional: false },
  { action: "openSettings", label: "Open Settings", optional: false },
];

const DIRECT_ROWS: ReadonlyArray<KeybindRowDef> = [
  { action: "directMute", label: "Direct Mute", optional: true },
  { action: "directDeafen", label: "Direct Deafen", optional: true },
  { action: "directScreenShare", label: "Direct Screen Share", optional: true },
  { action: "directLeave", label: "Direct Leave", optional: true },
  { action: "directChannel1", label: "Direct Channel 1", optional: true },
  { action: "directChannel2", label: "Direct Channel 2", optional: true },
  { action: "directChannel3", label: "Direct Channel 3", optional: true },
  { action: "directChannel4", label: "Direct Channel 4", optional: true },
  { action: "directChannel5", label: "Direct Channel 5", optional: true },
  { action: "directChannel6", label: "Direct Channel 6", optional: true },
  { action: "directChannel7", label: "Direct Channel 7", optional: true },
  { action: "directChannel8", label: "Direct Channel 8", optional: true },
  { action: "directChannel9", label: "Direct Channel 9", optional: true },
  { action: "directChannel0", label: "Direct Channel 0", optional: true },
  { action: "directSendChat", label: "Send Message to Chat", optional: true },
  { action: "directChatScrollUp", label: "Scroll Pinned Chat Up", optional: true },
  { action: "directChatScrollDown", label: "Scroll Pinned Chat Down", optional: true },
  { action: "directUnpinChat", label: "Unpin Pinned Chat (Direct Only)", optional: true },
];

// ---------------------------------------------------------------------------
// Layout primitives
// ---------------------------------------------------------------------------

interface SectionProps {
  title: string;
  hint?: string;
  action?: ReactNode;
  children: ReactNode;
}

function Section({ title, hint, action, children }: SectionProps) {
  return (
    <section className="rounded-md border border-[#27272a] bg-[#09090b]">
      <div className="flex items-center gap-2 border-b border-[#27272a] px-3 py-2">
        <h2 className="shrink-0 text-[10px] uppercase leading-none tracking-widest text-zinc-400">
          {title}
        </h2>
        {hint && (
          <span className="hidden min-w-0 truncate text-[9px] leading-none text-zinc-600 sm:inline">
            {hint}
          </span>
        )}
        {action && (
          <div className="ml-auto flex shrink-0 items-center gap-1">
            {action}
          </div>
        )}
      </div>
      <div className="p-3">{children}</div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Operating mode
// ---------------------------------------------------------------------------

function ModeSection({
  mode,
  onChange,
}: {
  mode: HotkeyMode;
  onChange: (mode: HotkeyMode) => void;
}) {
  const active = MODES.find((option) => option.value === mode) ?? MODES[0];

  return (
    <Section title="Operating Mode">
      <div
        role="radiogroup"
        aria-label="Operating mode"
        className="grid grid-cols-3 gap-1 rounded-md border border-[#27272a] bg-[#09090b] p-1"
      >
        {MODES.map((option) => {
          const selected = option.value === mode;
          return (
            <button
              key={option.value}
              type="button"
              role="radio"
              aria-checked={selected}
              onClick={() => {
                if (!selected) onChange(option.value);
              }}
              className={`rounded-sm px-2 py-1.5 text-[10px] leading-none transition-colors ${
                selected
                  ? "bg-zinc-100 text-zinc-950"
                  : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-100"
              }`}
            >
              {option.label}
            </button>
          );
        })}
      </div>
      <p className="mt-2 text-[10px] leading-relaxed text-zinc-500">
        {active.description}
      </p>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Keybinds
// ---------------------------------------------------------------------------

function KeybindGroup({
  title,
  rows,
  keybinds,
  onCommit,
}: {
  title: string;
  rows: ReadonlyArray<KeybindRowDef>;
  keybinds: KeybindMap;
  onCommit: (action: KeybindAction, chord: KeyChord | null) => void;
}) {
  return (
    <div>
      <h3 className="mb-1 text-[9px] uppercase tracking-widest text-zinc-600">
        {title}
      </h3>
      <ul className="flex flex-col gap-1">
        {rows.map((row) => (
          <li
            key={row.action}
            className="flex items-center justify-between gap-3 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5"
          >
            <span className="min-w-0 truncate text-[11px] text-zinc-300">
              {row.label}
            </span>
            <KeybindRecorder
              action={row.action}
              chord={keybinds[row.action] ?? null}
              optional={row.optional}
              onCommit={(chord) => onCommit(row.action, chord)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

function KeybindsSection({
  keybinds,
  onCommit,
}: {
  keybinds: KeybindMap;
  onCommit: (action: KeybindAction, chord: KeyChord | null) => void;
}) {
  return (
    <Section
      title="Keybinds"
      hint="Click a binding, then press keys · Esc cancels · Bksp clears direct"
    >
      <div className="flex flex-col gap-3">
        <KeybindGroup
          title="HUD & Sheets"
          rows={HUD_SHEET_ROWS}
          keybinds={keybinds}
          onCommit={onCommit}
        />
        <KeybindGroup
          title="Direct Global Hotkeys"
          rows={DIRECT_ROWS}
          keybinds={keybinds}
          onCommit={onCommit}
        />
      </div>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Guild channel manager
// ---------------------------------------------------------------------------

interface ChannelsSectionProps {
  channels: GuildChannelsView | null;
  guilds: GuildSettingsSummary[];
  onHide: (guildId: string, channelId: string) => Promise<boolean>;
  onRestore: (guildId: string, channelId?: string) => Promise<boolean>;
  onReorder: (
    guildId: string,
    channelId: string,
    toIndex: number,
  ) => Promise<boolean>;
  onRefresh: () => Promise<boolean>;
}

function ChannelsSection({
  channels,
  guilds,
  onHide,
  onRestore,
  onReorder,
  onRefresh,
}: ChannelsSectionProps) {
  const guildId = channels?.guildId ?? null;
  const visible = channels?.visible ?? [];
  const hidden = channels?.hidden ?? [];

  return (
    <Section
      title="Guild Channels"
      action={
        <button
          type="button"
          className={SMALL_BUTTON}
          onClick={() => void onRefresh()}
          title="Re-sync voice channels from Discord"
        >
          <RefreshCw size={10} aria-hidden="true" />
          Refresh
        </button>
      }
    >
      {channels ? (
        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-2 text-[10px]">
            <Hash size={11} className="shrink-0 text-zinc-500" aria-hidden="true" />
            <span className="min-w-0 truncate text-zinc-200">
              {channels.guildName ?? "No active server"}
            </span>
            <span className="shrink-0 rounded-sm border border-[#27272a] bg-zinc-900/70 px-1 py-[1px] text-[8px] uppercase leading-none tracking-wider text-zinc-400">
              {SOURCE_LABEL[channels.source]}
            </span>
            {guildId !== null && hidden.length > 0 && (
              <button
                type="button"
                className={`${SMALL_BUTTON} ml-auto`}
                onClick={() => void onRestore(guildId)}
              >
                <RotateCcw size={10} aria-hidden="true" />
                Restore all ({hidden.length})
              </button>
            )}
          </div>

          {guildId === null ? (
            <p className="rounded-sm border border-dashed border-[#27272a] px-2 py-2 text-[10px] leading-tight text-zinc-500">
              Join a voice channel to load its server&apos;s channel list.
            </p>
          ) : (
            <>
              {visible.length === 0 ? (
                <p className="rounded-sm border border-dashed border-[#27272a] px-2 py-2 text-[10px] leading-tight text-zinc-500">
                  No visible channels — restore a hidden channel or refresh from
                  Discord.
                </p>
              ) : (
                <ul aria-label="Visible channels" className="flex flex-col gap-1">
                  {visible.map((slot, index) => (
                    <li
                      key={slot.id}
                      className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1"
                    >
                      <span className="w-4 shrink-0 text-right text-[9px] tabular-nums text-zinc-600">
                        {index === 9 ? 0 : index + 1}
                      </span>
                      <span className="min-w-0 flex-1 truncate text-[11px] text-zinc-200">
                        #{slot.name}
                      </span>
                      <span className="w-6 shrink-0 text-right text-[9px] tabular-nums text-zinc-600">
                        {slot.memberCount ?? "–"}
                      </span>
                      <button
                        type="button"
                        aria-label={`Move ${slot.name} up`}
                        title="Move up"
                        disabled={index === 0}
                        onClick={() =>
                          void onReorder(guildId, slot.id, index - 1)
                        }
                        className={ICON_BUTTON}
                      >
                        <ArrowUp size={11} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        aria-label={`Move ${slot.name} down`}
                        title="Move down"
                        disabled={index >= visible.length - 1}
                        onClick={() =>
                          void onReorder(guildId, slot.id, index + 1)
                        }
                        className={ICON_BUTTON}
                      >
                        <ArrowDown size={11} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        aria-label={`Hide ${slot.name}`}
                        title="Hide from Command Sheet slots"
                        onClick={() => void onHide(guildId, slot.id)}
                        className={ICON_BUTTON}
                      >
                        <EyeOff size={11} aria-hidden="true" />
                      </button>
                    </li>
                  ))}
                </ul>
              )}

              {hidden.length > 0 && (
                <div className="flex flex-col gap-1">
                  <h3 className="text-[9px] uppercase tracking-widest text-zinc-600">
                    Hidden ({hidden.length})
                  </h3>
                  <ul aria-label="Hidden channels" className="flex flex-col gap-1">
                    {hidden.map((slot) => (
                      <li
                        key={slot.id}
                        className="flex items-center gap-2 rounded-sm border border-dashed border-[#27272a] bg-[#09090b] px-2 py-1"
                      >
                        <span className="min-w-0 flex-1 truncate text-[11px] text-zinc-500 line-through decoration-zinc-700">
                          #{slot.name}
                        </span>
                        <button
                          type="button"
                          aria-label={`Restore ${slot.name}`}
                          onClick={() => void onRestore(guildId, slot.id)}
                          className={SMALL_BUTTON}
                        >
                          <RotateCcw size={10} aria-hidden="true" />
                          Restore
                        </button>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </>
          )}
        </div>
      ) : (
        <p className="rounded-sm border border-dashed border-[#27272a] px-2 py-2 text-[10px] leading-tight text-zinc-500">
          No channel profile loaded yet — join a voice channel or refresh.
        </p>
      )}

      {guilds.length > 0 && (
        <div className="mt-3 flex flex-col gap-1">
          <h3 className="text-[9px] uppercase tracking-widest text-zinc-600">
            Cached Servers
          </h3>
          <ul aria-label="Cached servers" className="flex flex-col gap-1">
            {guilds.map((guild) => {
              const active = guild.guildId === guildId;
              return (
                <li
                  key={guild.guildId}
                  className={`flex items-center gap-2 rounded-sm border px-2 py-1 ${
                    active
                      ? "border-zinc-500 bg-zinc-900/60"
                      : "border-[#27272a]/70 bg-[#09090b]"
                  }`}
                >
                  <span className="min-w-0 flex-1 truncate text-[11px] text-zinc-200">
                    {guild.guildName ?? guild.guildId}
                    {active && (
                      <span className="ml-1.5 text-[8px] uppercase tracking-wider text-zinc-500">
                        current
                      </span>
                    )}
                  </span>
                  <span className="shrink-0 text-[9px] tabular-nums text-zinc-500">
                    {guild.channelCount} ch
                    {guild.hiddenCount > 0
                      ? ` · ${guild.hiddenCount} hidden`
                      : ""}
                  </span>
                  {guild.hiddenCount > 0 && (
                    <button
                      type="button"
                      className={SMALL_BUTTON}
                      title={`Restore ${guild.hiddenCount} hidden channel(s)`}
                      onClick={() => void onRestore(guild.guildId)}
                    >
                      <RotateCcw size={10} aria-hidden="true" />
                      Restore ({guild.hiddenCount})
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Phase 5 — monochrome toggle primitives
// ---------------------------------------------------------------------------

function ToggleSwitch({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full border transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
        checked
          ? "border-zinc-100 bg-zinc-100"
          : "border-[#27272a] bg-zinc-900 hover:border-zinc-500"
      }`}
    >
      <span
        aria-hidden="true"
        className={`pointer-events-none inline-block h-2.5 w-2.5 rounded-full transition-transform ${
          checked ? "translate-x-[14px] bg-zinc-950" : "translate-x-[2px] bg-zinc-500"
        }`}
      />
    </button>
  );
}

function ToggleRow({
  label,
  description,
  checked,
  onChange,
  disabled = false,
}: {
  label: string;
  description?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <li className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[11px] text-zinc-200">{label}</span>
        {description && (
          <span className="text-[9px] leading-snug text-zinc-500">
            {description}
          </span>
        )}
      </span>
      <ToggleSwitch
        checked={checked}
        onChange={onChange}
        label={label}
        disabled={disabled}
      />
    </li>
  );
}

// ---------------------------------------------------------------------------
// Phase 5 — Command Mode
// ---------------------------------------------------------------------------

function CommandModeSection({
  closeSheetOnAction,
  onChange,
}: {
  closeSheetOnAction: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <Section title="Command Mode">
      <ul className="flex flex-col gap-1">
        <ToggleRow
          label="Close Command Sheet after action"
          description="M / D / S / L and channel joins close the sheet. When off, the sheet stays open and the 10 s countdown restarts from full."
          checked={closeSheetOnAction}
          onChange={onChange}
        />
      </ul>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Phase 5 — Notifications
// ---------------------------------------------------------------------------

const PRESENCE_LABEL: Record<PresenceStatus, string> = {
  online: "Online",
  idle: "Idle",
  dnd: "Do not disturb",
  invisible: "Invisible",
  offline: "Offline",
  unknown: "Unknown",
};

function ToastTimeoutField({
  timeoutMs,
  onCommit,
}: {
  timeoutMs: number;
  onCommit: (ms: number) => void;
}) {
  const seconds = Math.round(timeoutMs / 1000);
  const [draft, setDraft] = useState(String(seconds));

  useEffect(() => {
    setDraft(String(seconds));
  }, [seconds]);

  const commit = () => {
    const parsed = Number.parseInt(draft, 10);
    if (Number.isNaN(parsed)) {
      setDraft(String(seconds));
      return;
    }
    const clampedMs = Math.min(
      TOAST_TIMEOUT_MAX_MS,
      Math.max(TOAST_TIMEOUT_MIN_MS, parsed * 1000),
    );
    setDraft(String(Math.round(clampedMs / 1000)));
    if (clampedMs !== timeoutMs) onCommit(clampedMs);
  };

  return (
    <li className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
      <span className="min-w-0 flex-1 truncate text-[11px] text-zinc-200">
        Toast timeout
        <span className="ml-1 text-[9px] text-zinc-500">
          ({TOAST_TIMEOUT_MIN_MS / 1000}–{TOAST_TIMEOUT_MAX_MS / 1000} s)
        </span>
      </span>
      <input
        type="number"
        min={TOAST_TIMEOUT_MIN_MS / 1000}
        max={TOAST_TIMEOUT_MAX_MS / 1000}
        step={1}
        value={draft}
        aria-label="Toast timeout in seconds"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            event.currentTarget.blur();
          }
        }}
        className="w-14 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 text-right font-mono text-[10px] leading-none tabular-nums text-zinc-100 outline-none focus:border-zinc-500"
      />
      <span className="shrink-0 text-[9px] text-zinc-500">sec</span>
    </li>
  );
}

function NotificationsSection({
  settings,
  presence,
  onSave,
  onReauth,
  reauthBusy,
}: {
  settings: SettingsState;
  presence: PresenceState | null;
  onSave: (patch: SettingsPatch) => void;
  onReauth: () => void;
  reauthBusy: boolean;
}) {
  const status: PresenceStatus = presence?.status ?? "unknown";
  const sourceLabel =
    presence === null
      ? "unknown"
      : presence.source === "rpc"
        ? "RPC"
        : presence.source === "manual"
          ? "manual"
          : "unknown";
  const suppressed =
    presence?.notificationsSuppressed ?? settings.presenceOverride === "quiet";

  return (
    <Section title="Notifications" hint="Live message toasts and status gating">
      <ul className="flex flex-col gap-1">
        <ToggleRow
          label="Enable live notifications"
          description="Show a monochrome toast when a message arrives in the pinned channel, active voice channel or a DM."
          checked={settings.notificationsEnabled}
          onChange={(next) => onSave({ notificationsEnabled: next })}
        />
        <ToggleRow
          label="Notify for direct messages"
          checked={settings.notifyDms}
          disabled={!settings.notificationsEnabled}
          onChange={(next) => onSave({ notifyDms: next })}
        />
        <ToastTimeoutField
          timeoutMs={settings.toastTimeoutMs}
          onCommit={(ms) => onSave({ toastTimeoutMs: ms })}
        />
        <ToggleRow
          label="Quiet mode (suppress popups)"
          description="Never pops toasts while on. The mini-chat and message history keep updating."
          checked={settings.presenceOverride === "quiet"}
          onChange={(next) =>
            onSave({ presenceOverride: next ? "quiet" : "auto" })
          }
        />
        <li className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5 text-[10px]">
          <Bell size={11} className="shrink-0 text-zinc-500" aria-hidden="true" />
          <span className="w-16 shrink-0 text-zinc-500">Presence</span>
          <span
            className="min-w-0 flex-1 truncate text-zinc-200"
            title={`${PRESENCE_LABEL[status]} · source ${sourceLabel}`}
          >
            {PRESENCE_LABEL[status]}
            <span className="ml-1 text-[9px] text-zinc-500">· {sourceLabel}</span>
          </span>
          <span
            className={`shrink-0 rounded-sm border px-1 py-[1px] text-[8px] uppercase leading-none tracking-wider ${
              suppressed
                ? "border-zinc-400 bg-zinc-900/80 text-zinc-200"
                : "border-[#27272a] bg-zinc-900/70 text-zinc-500"
            }`}
          >
            {suppressed ? "popups suppressed" : "popups active"}
          </span>
        </li>
      </ul>

      {!settings.messageStreamAvailable && (
        <div className="mt-2 flex items-start gap-2 rounded-sm border border-[#27272a] bg-zinc-900/60 px-2 py-1.5 text-[10px] leading-tight">
          <AlertCircle
            size={12}
            className="mt-[1px] shrink-0 text-zinc-500"
            aria-hidden="true"
          />
          <div className="min-w-0 flex-1">
            <p className="text-zinc-200">Live message stream unavailable</p>
            <p className="mt-0.5 text-[9px] leading-snug text-zinc-500">
              The cached Discord token lacks the{" "}
              <code className="text-zinc-400">messages.read</code> scope.
              Re-authorize to receive live messages — popups stay disabled
              until then.
            </p>
          </div>
        </div>
      )}
      <div className="mt-2 flex items-center justify-between gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
        <span className="min-w-0 text-[9px] leading-snug text-zinc-500">
          Reconnect Discord authorization or refresh message permissions.
        </span>
        <button
          type="button"
          className={SMALL_BUTTON}
          disabled={reauthBusy}
          onClick={onReauth}
        >
          <RefreshCw
            size={10}
            className={reauthBusy ? "animate-spin" : undefined}
            aria-hidden="true"
          />
          Re-authorize Discord
        </button>
      </div>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Phase 5 — Pinned mini-chat
// ---------------------------------------------------------------------------

const CAPABILITY_LABEL: Record<SendCapability, string> = {
  ready: "Ready to send",
  missingScope: "read-only · missing scope",
  notConfigured: "read-only · not configured",
  discordDisconnected: "Discord offline",
};

const PINNED_HEIGHT_OPTIONS: ReadonlyArray<{
  value: PinnedChatHeightPreset;
  label: string;
}> = [
  { value: "compact", label: "Compact" },
  { value: "standard", label: "Standard (1.5x)" },
  { value: "tall", label: "Tall" },
];

function PinnedChatSection({
  settings,
  channels,
  miniChat,
  onPin,
  onSaveWebhook,
  onSaveSettings,
  saving,
}: {
  settings: SettingsState;
  channels: GuildChannelsView | null;
  miniChat: MiniChatView | null;
  onPin: (channelId: string | null) => Promise<boolean>;
  onSaveWebhook: (url: string) => Promise<boolean>;
  onSaveSettings: (patch: SettingsPatch) => Promise<boolean>;
  saving: boolean;
}) {
  const [channelIdDraft, setChannelIdDraft] = useState("");
  const [webhookDraft, setWebhookDraft] = useState("");
  const [autoHideSeconds, setAutoHideSeconds] = useState(
    String(Math.round((settings.pinnedChatAutoHideMs ?? 10_000) / 1000)),
  );

  useEffect(() => {
    setAutoHideSeconds(String(Math.round((settings.pinnedChatAutoHideMs ?? 10_000) / 1000)));
  }, [settings.pinnedChatAutoHideMs]);

  const pinnedId = settings.pinnedChatChannelId;
  const cachedOptions = new Map<string, CachedChannelOption>();
  for (const option of settings.cachedChannels ?? []) {
    cachedOptions.set(option.id, option);
  }
  for (const slot of [...(channels?.visible ?? []), ...(channels?.hidden ?? [])]) {
    const guildId = slot.guildId ?? channels?.guildId;
    if (guildId === null || guildId === undefined) continue;
    cachedOptions.set(slot.id, {
      id: slot.id,
      name: slot.name,
      guildId,
      guildName: slot.guildName ?? channels?.guildName ?? null,
      type: "voice",
    });
  }
  const options = [...cachedOptions.values()].sort((a, b) => {
    const guildCompare = (a.guildName ?? a.guildId).localeCompare(b.guildName ?? b.guildId);
    if (guildCompare !== 0) return guildCompare;
    if (a.type !== b.type) return a.type === "text" ? -1 : 1;
    return a.name.localeCompare(b.name);
  });
  const pinnedKnown = pinnedId !== null && options.some((slot) => slot.id === pinnedId);
  const displayMode: PinnedChatDisplayMode =
    settings.pinnedChatDisplayMode ?? "always";
  const heightPreset: PinnedChatHeightPreset =
    settings.pinnedChatHeightPreset ?? "standard";
  const lastSendError: MessageSendError | null =
    miniChat?.lastSendError ?? null;

  const pinnedLabel =
    pinnedId === null
      ? "No channel pinned"
      : settings.pinnedChatChannelName
        ? `#${settings.pinnedChatChannelName}`
        : pinnedId;

  const handlePick = (value: string) => {
    void onPin(value === "" ? null : value);
  };

  const handlePinDraft = () => {
    const id = channelIdDraft.trim();
    if (!id) return;
    void onPin(id).then((ok) => {
      if (ok) setChannelIdDraft("");
    });
  };

  const handleSaveWebhook = () => {
    const url = webhookDraft.trim();
    if (!url) return;
    void onSaveWebhook(url).then((ok) => {
      if (ok) setWebhookDraft("");
    });
  };

  return (
    <Section
      title="Pinned Mini-Chat"
      hint="Follow one channel on the HUD · T replies in Command Mode"
    >
      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
          <label
            htmlFor="pinned-chat-display-mode"
            className="w-28 shrink-0 text-[10px] text-zinc-500"
          >
            Pinned Chat Visibility
          </label>
          <select
            id="pinned-chat-display-mode"
            value={displayMode}
            onChange={(event) =>
              void onSaveSettings({
                pinnedChatDisplayMode: event.target.value as PinnedChatDisplayMode,
              })
            }
            className="min-w-0 flex-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] text-zinc-100 outline-none focus:border-zinc-500"
          >
            <option value="always">Always Visible</option>
            <option value="on_activity">Show on New Message (Auto-Hide)</option>
          </select>
        </div>
        {displayMode === "on_activity" && (
          <div className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
            <label
              htmlFor="pinned-chat-auto-hide-seconds"
              className="min-w-0 flex-1 text-[10px] text-zinc-500"
            >
              Auto-hide after new message
            </label>
            <input
              id="pinned-chat-auto-hide-seconds"
              type="number"
              min={2}
              max={60}
              step={1}
              value={autoHideSeconds}
              onChange={(event) => setAutoHideSeconds(event.target.value)}
              onBlur={() => {
                const parsed = Number.parseInt(autoHideSeconds, 10);
                const seconds = Number.isNaN(parsed)
                  ? Math.round((settings.pinnedChatAutoHideMs ?? 10_000) / 1000)
                  : Math.min(60, Math.max(2, parsed));
                setAutoHideSeconds(String(seconds));
                void onSaveSettings({ pinnedChatAutoHideMs: seconds * 1000 });
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter") event.currentTarget.blur();
              }}
              className="w-14 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 text-right font-mono text-[10px] leading-none tabular-nums text-zinc-100 outline-none focus:border-zinc-500"
            />
            <span className="shrink-0 text-[9px] text-zinc-500">sec</span>
          </div>
        )}
        <div className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5">
          <span className="w-28 shrink-0 text-[10px] text-zinc-500">
            Mini-Chat Height
          </span>
          <div
            role="radiogroup"
            aria-label="Mini-Chat Height"
            className="grid min-w-0 flex-1 grid-cols-3 gap-1 rounded-md border border-[#27272a] bg-[#09090b] p-1"
          >
            {PINNED_HEIGHT_OPTIONS.map((option) => {
              const selected = option.value === heightPreset;
              return (
                <button
                  key={option.value}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  onClick={() => {
                    if (!selected) {
                      void onSaveSettings({
                        pinnedChatHeightPreset: option.value,
                      });
                    }
                  }}
                  className={`rounded-sm px-1 py-1 text-[10px] leading-none transition-colors ${
                    selected
                      ? "bg-zinc-100 text-zinc-950"
                      : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-100"
                  }`}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Pin size={11} className="shrink-0 text-zinc-500" aria-hidden="true" />
          <span
            className="min-w-0 flex-1 truncate text-[11px] text-zinc-200"
            title={pinnedId ?? undefined}
          >
            {pinnedLabel}
          </span>
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={pinnedId === null || saving}
            onClick={() => void onPin(null)}
          >
            Clear
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <label
            htmlFor="pinned-channel-select"
            className="w-20 shrink-0 text-[10px] text-zinc-500"
          >
            Channel
          </label>
          <select
            id="pinned-channel-select"
            value={pinnedId ?? ""}
            disabled={saving}
            onChange={(event) => handlePick(event.target.value)}
            className="min-w-0 flex-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] text-zinc-100 outline-none focus:border-zinc-500 disabled:opacity-50"
          >
            <option value="">None</option>
            {options.map((slot) => (
              <option key={slot.id} value={slot.id}>
                {slot.type === "voice" ? "🔊 " : "#"}{slot.name} · {slot.guildName ?? slot.guildId}
              </option>
            ))}
            {pinnedId !== null && !pinnedKnown && (
              <option value={pinnedId}>
                {settings.pinnedChatChannelName
                  ? `#${settings.pinnedChatChannelName}`
                  : pinnedId}
              </option>
            )}
          </select>
        </div>

        <div className="flex items-center gap-1.5">
          <label
            htmlFor="pinned-channel-id"
            className="w-20 shrink-0 text-[10px] text-zinc-500"
          >
            Channel ID
          </label>
          <input
            id="pinned-channel-id"
            type="text"
            value={channelIdDraft}
            placeholder="DM or channel snowflake"
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setChannelIdDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                handlePinDraft();
              }
            }}
            className="min-w-0 flex-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] text-zinc-100 outline-none placeholder:text-zinc-600 focus:border-zinc-500"
          />
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={channelIdDraft.trim() === "" || saving}
            onClick={handlePinDraft}
          >
            Pin
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <label
            htmlFor="pinned-webhook"
            className="w-20 shrink-0 text-[10px] text-zinc-500"
          >
            Webhook URL
          </label>
          <input
            id="pinned-webhook"
            type="url"
            value={webhookDraft}
            placeholder="https://discord.com/api/webhooks/…"
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setWebhookDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                handleSaveWebhook();
              }
            }}
            className="min-w-0 flex-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] text-zinc-100 outline-none placeholder:text-zinc-600 focus:border-zinc-500"
          />
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={webhookDraft.trim() === "" || saving}
            onClick={handleSaveWebhook}
          >
            Save
          </button>
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={saving}
            onClick={() => void onSaveWebhook("")}
          >
            Remove
          </button>
        </div>

        <p className="text-[9px] leading-snug text-zinc-500">
          The webhook URL is stored write-only and only used for guild
          channels; DMs always send via Discord RPC.
        </p>

        <div className="flex items-center gap-2 rounded-sm border border-[#27272a]/70 bg-[#09090b] px-2 py-1.5 text-[10px]">
          <span className="w-20 shrink-0 text-zinc-500">Send route</span>
          <span
            className="min-w-0 flex-1 truncate text-zinc-200"
            title={CAPABILITY_LABEL[settings.sendCapability]}
          >
            {CAPABILITY_LABEL[settings.sendCapability]}
          </span>
          {lastSendError !== null && (
            <span
              className="min-w-0 max-w-[55%] truncate text-[9px] text-zinc-400"
              title={lastSendError.message}
            >
              {lastSendError.message}
            </span>
          )}
        </div>
      </div>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Phase 6 — Message sending (Discord bot token)
// ---------------------------------------------------------------------------

const BOT_TOKEN_STATUS: Record<BotTokenSource, string> = {
  env: "Using bot token from .env",
  config: "Bot token saved in config.json",
  none: "No bot token — RPC OAuth cannot send messages",
};

function MessageSendingSection({
  settings,
  onSaveSettings,
}: {
  settings: SettingsState;
  onSaveSettings: (patch: SettingsPatch) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);

  const handleSave = () => {
    const token = draft.trim();
    if (token === "" || busy) return;
    setBusy(true);
    void onSaveSettings({ botToken: token }).then((ok) => {
      if (ok) setDraft("");
      setBusy(false);
    });
  };

  const handleClear = () => {
    if (busy) return;
    setBusy(true);
    void onSaveSettings({ botToken: "" }).then(() => {
      setDraft("");
      setBusy(false);
    });
  };

  const placeholder = settings.hasBotToken
    ? "Token saved — leave blank to keep"
    : "DISCORD_BOT_TOKEN value…";

  return (
    <Section
      title="Message Sending"
      hint="Discord bot token for REST sends · webhook URL is the fallback"
    >
      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-1.5">
          <label
            htmlFor="bot-token"
            className="w-20 shrink-0 text-[10px] text-zinc-500"
          >
            Bot Token
          </label>
          <input
            id="bot-token"
            type="password"
            value={draft}
            placeholder={placeholder}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                handleSave();
              }
            }}
            className="min-w-0 flex-1 rounded-sm border border-[#27272a] bg-zinc-900 px-1.5 py-1 font-mono text-[10px] text-zinc-100 outline-none placeholder:text-zinc-600 focus:border-zinc-500"
          />
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={draft.trim() === "" || busy}
            onClick={handleSave}
          >
            Save token
          </button>
          <button
            type="button"
            className={SMALL_BUTTON}
            disabled={busy || (!settings.hasBotToken && settings.botTokenSource === "none")}
            onClick={handleClear}
          >
            Clear token
          </button>
        </div>

        <p
          className="text-[9px] leading-snug text-zinc-500"
          title={BOT_TOKEN_STATUS[settings.botTokenSource]}
        >
          {BOT_TOKEN_STATUS[settings.botTokenSource]}
        </p>
        <p className="text-[9px] leading-snug text-zinc-600">
          The token is stored write-only in config.json (or read from
          DISCORD_BOT_TOKEN in .env) and used for channel REST sends. Without a
          token, a pinned-channel webhook URL can still send guild messages;
          RPC OAuth cannot send messages.
        </p>
      </div>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

function StatusSection({
  settings,
  onRetryHook,
  onOpenAccessibility,
}: {
  settings: SettingsState;
  onRetryHook: () => Promise<void>;
  onOpenAccessibility: () => Promise<void>;
}) {
  const { hookStatus, accessibility, discordConnected } = settings;

  let hookLabel: string;
  switch (hookStatus.state) {
    case "starting":
      hookLabel = "Starting…";
      break;
    case "running":
      hookLabel = "Running";
      break;
    case "permissionDenied":
      hookLabel = "Permission denied";
      break;
    case "failed":
      hookLabel = hookStatus.message || "Failed";
      break;
  }

  const accessibilityLabel =
    accessibility === "notRequired"
      ? "Not required"
      : accessibility === "granted"
        ? "Granted"
        : "Denied";

  return (
    <Section title="Status">
      <ul className="flex flex-col gap-1.5 text-[10px]">
        <li className="flex items-center gap-2">
          <span className="w-28 shrink-0 text-zinc-500">Keyboard hook</span>
          <span
            className="min-w-0 flex-1 truncate text-zinc-200"
            title={hookLabel}
          >
            {hookLabel}
          </span>
          <button
            type="button"
            className={SMALL_BUTTON}
            onClick={() => void onRetryHook()}
          >
            <RefreshCw size={10} aria-hidden="true" />
            Retry
          </button>
        </li>
        <li className="flex items-center gap-2">
          <span className="w-28 shrink-0 text-zinc-500">Accessibility</span>
          <span className="min-w-0 flex-1 truncate text-zinc-200">
            {accessibilityLabel}
          </span>
          {accessibility === "denied" && (
            <button
              type="button"
              className={SMALL_BUTTON}
              onClick={() => void onOpenAccessibility()}
            >
              Open Settings
            </button>
          )}
        </li>
        <li className="flex items-center gap-2">
          <span className="w-28 shrink-0 text-zinc-500">Discord</span>
          <span className="flex min-w-0 flex-1 items-center gap-1.5 text-zinc-200">
            <span
              className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                discordConnected ? "bg-zinc-100" : "bg-zinc-600"
              }`}
              aria-hidden="true"
            />
            {discordConnected ? "Connected" : "Offline"}
          </span>
        </li>
      </ul>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Window shell
// ---------------------------------------------------------------------------

/**
 * Dedicated interactive settings window (`label: "settings"`, 560×640). Rendered
 * by `App.tsx` when the window label is `settings`. Monochrome `#09090b` /
 * `#27272a` shadcn-style surface with a drag-region title bar: operating mode
 * selector, Command Mode toggle, interactive keybind recorder, notifications,
 * pinned mini-chat, guild channel manager and status.
 */
export function SettingsWindow() {
  const {
    ready,
    settings,
    channels,
    presence,
    miniChat,
    error,
    clearError,
    save,
    hideChannel,
    restoreChannels,
    reorderChannel,
    refreshChannels,
    setPinnedChannel,
    reauth,
    retryHook,
    openAccessibility,
  } = useSettingsBridge();
  const [pinning, setPinning] = useState(false);
  const [reauthBusy, setReauthBusy] = useState(false);

  const handleClose = () => {
    void closeSettingsWindow().catch(() => undefined);
  };

  const handleModeChange = (mode: HotkeyMode) => {
    void save({ hotkeyMode: mode });
  };

  const handleKeybindCommit = (
    action: KeybindAction,
    chord: KeyChord | null,
  ) => {
    if (!settings) return;
    const keybinds: KeybindMap = { ...settings.keybinds, [action]: chord };
    void save({ keybinds });
  };

  const handlePinChannel = async (channelId: string | null): Promise<boolean> => {
    setPinning(true);
    try {
      return await setPinnedChannel(channelId);
    } finally {
      setPinning(false);
    }
  };

  const handleSaveWebhook = (url: string): Promise<boolean> =>
    save({ pinnedChatWebhookUrl: url });

  const handleReauth = () => {
    if (reauthBusy) return;
    setReauthBusy(true);
    void reauth().finally(() => setReauthBusy(false));
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#09090b] font-mono text-[11px] text-zinc-300">
      <header
        data-tauri-drag-region
        className="flex h-10 shrink-0 items-center gap-2 border-b border-[#27272a] bg-[#09090b] px-3"
      >
        <Settings size={14} className="shrink-0 text-zinc-400" aria-hidden="true" />
        <span
          data-tauri-drag-region
          className="text-[11px] uppercase tracking-widest text-zinc-200"
        >
          Discord Overlay
        </span>
        <span data-tauri-drag-region className="text-[10px] text-zinc-600">
          / settings
        </span>
        <button
          type="button"
          onClick={handleClose}
          aria-label="Close settings"
          className="ml-auto inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-sm border border-transparent text-zinc-500 transition-colors hover:border-[#27272a] hover:bg-zinc-900 hover:text-zinc-100"
        >
          <X size={13} aria-hidden="true" />
        </button>
      </header>

      {error && (
        <div
          role="alert"
          className="flex shrink-0 items-start gap-2 border-b border-[#27272a] bg-zinc-900/80 px-3 py-2 text-[10px] leading-tight text-zinc-200"
        >
          <AlertCircle
            size={12}
            className="mt-[1px] shrink-0 text-zinc-400"
            aria-hidden="true"
          />
          <span className="min-w-0 flex-1 break-words">{error}</span>
          <button
            type="button"
            onClick={clearError}
            aria-label="Dismiss error"
            className="shrink-0 text-zinc-500 transition-colors hover:text-zinc-200"
          >
            <X size={11} aria-hidden="true" />
          </button>
        </div>
      )}

      <main className="settings-scroll min-h-0 flex-1 overflow-y-auto">
        {settings ? (
          <div className="mx-auto flex w-full max-w-[600px] flex-col gap-3 p-4">
            <ModeSection
              mode={settings.hotkeyMode}
              onChange={handleModeChange}
            />
            <CommandModeSection
              closeSheetOnAction={settings.closeSheetOnAction}
              onChange={(next) => void save({ closeSheetOnAction: next })}
            />
            <KeybindsSection
              keybinds={settings.keybinds}
              onCommit={handleKeybindCommit}
            />
            <NotificationsSection
              settings={settings}
              presence={presence}
              onSave={(patch) => void save(patch)}
              onReauth={handleReauth}
              reauthBusy={reauthBusy}
            />
            <PinnedChatSection
              settings={settings}
              channels={channels}
              miniChat={miniChat}
              onPin={handlePinChannel}
              onSaveWebhook={handleSaveWebhook}
              onSaveSettings={save}
              saving={pinning}
            />
            <MessageSendingSection settings={settings} onSaveSettings={save} />
            <ChannelsSection
              channels={channels}
              guilds={settings.guilds}
              onHide={hideChannel}
              onRestore={restoreChannels}
              onReorder={reorderChannel}
              onRefresh={refreshChannels}
            />
            <StatusSection
              settings={settings}
              onRetryHook={retryHook}
              onOpenAccessibility={openAccessibility}
            />
          </div>
        ) : (
          <div className="flex h-full items-center justify-center p-6 text-center text-[11px] leading-relaxed text-zinc-500">
            {ready
              ? "Settings are unavailable. Launch the desktop app to edit keybinds and guild channels."
              : "Loading settings…"}
          </div>
        )}
      </main>
    </div>
  );
}
