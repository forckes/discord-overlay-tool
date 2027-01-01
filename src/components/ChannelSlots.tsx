import { Hash, RotateCcw, Users } from "lucide-react";
import type {
  ChannelListSource,
  ChannelSlot,
  GuildChannelsView,
} from "../lib/tauri-bridge";

const MAX_RENDERED_SLOTS = 10;

const SOURCE_LABEL: Record<ChannelListSource, string> = {
  live: "LIVE",
  cached: "CACHED",
  recent: "RECENT",
};

export interface ChannelSlotsProps {
  channels: GuildChannelsView;
  /** Currently connected Discord voice channel id, if any. */
  activeChannelId: string | null;
}

/** Keys 1..=9 map to slots 0..=8; key 0 maps to slot 9. */
function slotKeyLabel(index: number): string {
  return index === 9 ? "0" : String(index + 1);
}

function slotTooltip(slot: ChannelSlot): string {
  return slot.guildName ? `#${slot.name} · ${slot.guildName}` : `#${slot.name}`;
}

function sourceBadgeClass(source: ChannelListSource): string {
  switch (source) {
    case "live":
      return "border-zinc-400 bg-zinc-900/70 text-zinc-200";
    case "cached":
      return "border-[#27272a] bg-zinc-900/70 text-zinc-400";
    case "recent":
      return "border-[#27272a] bg-zinc-900/70 text-zinc-500";
  }
}

function emptyMessage(source: ChannelListSource): string {
  switch (source) {
    case "live":
      return "No voice channels in this server";
    case "cached":
      return "No cached channels for this server";
    case "recent":
      return "No recent channels — join a voice channel";
  }
}

function HiddenChannelsList({
  hidden,
  selectedIndex,
}: {
  hidden: ChannelSlot[];
  selectedIndex: number;
}) {
  if (hidden.length === 0) {
    return (
      <p className="rounded-sm border border-dashed border-[#27272a] px-1.5 py-2 text-center text-[9px] leading-tight text-zinc-500">
        No hidden channels
      </p>
    );
  }

  return (
    <ul aria-label="Hidden channels" className="mt-1 flex flex-col gap-[1px]">
      {hidden.map((slot, index) => {
        const selected = index === selectedIndex;
        return (
          <li
            key={slot.id}
            data-selected={selected ? "true" : undefined}
            title={`Enter restores ${slotTooltip(slot)}`}
            className={`flex h-[21px] items-center gap-1.5 rounded-sm border px-1 ${
              selected
                ? "border-zinc-100 bg-zinc-100 text-zinc-950"
                : "border-[#27272a]/70 bg-[#09090b]/60 text-zinc-400"
            }`}
          >
            <RotateCcw
              size={10}
              className={`shrink-0 ${selected ? "text-zinc-700" : "text-zinc-500"}`}
              aria-hidden="true"
            />
            <span className="min-w-0 flex-1 truncate text-[10px] leading-[11px]">
              #{slot.name}
            </span>
            <span
              className={`shrink-0 text-[8px] uppercase leading-none tracking-wider ${
                selected ? "text-zinc-600" : "text-zinc-600"
              }`}
            >
              restore
            </span>
          </li>
        );
      })}
    </ul>
  );
}

/**
 * Monochrome voice-channel sheet rendered inside the Command Drawer while the
 * channel sheet is expanded. Purely presentational and click-through: every
 * mutation (join, reorder, hide, restore) is driven by the Rust keyboard hook.
 */
export function ChannelSlots({ channels, activeChannelId }: ChannelSlotsProps) {
  const { guildName, source, selectedIndex, visible, hidden, hiddenViewOpen } =
    channels;
  const visibleSlots = visible.slice(0, MAX_RENDERED_SLOTS);
  const hiddenCount = hidden.length;

  return (
    <div
      aria-label="Voice channels"
      className="mt-1.5 flex flex-col gap-1 border-t border-[#27272a] pt-1"
    >
      <div className="flex items-center gap-1.5 text-[9px] leading-none">
        <Hash size={10} className="shrink-0 text-zinc-500" aria-hidden="true" />
        <span
          className="min-w-0 truncate uppercase tracking-widest text-zinc-400"
          title={guildName ?? undefined}
        >
          {guildName ?? "Voice Channels"}
        </span>
        <span className="ml-auto inline-flex shrink-0 items-center gap-1">
          {hiddenCount > 0 && (
            <span className="inline-flex items-center gap-0.5 rounded-sm border border-zinc-400 bg-zinc-900/80 px-1 py-[1px] text-[8px] uppercase leading-none tracking-wider text-zinc-200">
              <kbd className="text-zinc-100">[U]</kbd>
              Restore ({hiddenCount})
            </span>
          )}
          <span
            className={`rounded-sm border px-1 py-[1px] text-[8px] uppercase leading-none tracking-wider ${sourceBadgeClass(
              source,
            )}`}
          >
            {SOURCE_LABEL[source]}
          </span>
        </span>
      </div>

      {hiddenViewOpen ? (
        <HiddenChannelsList hidden={hidden} selectedIndex={selectedIndex} />
      ) : visibleSlots.length === 0 ? (
        <p className="rounded-sm border border-dashed border-[#27272a] px-1.5 py-2 text-center text-[9px] leading-tight text-zinc-500">
          {emptyMessage(source)}
        </p>
      ) : (
        <ul className="mt-1 flex flex-col gap-[1px]">
          {visibleSlots.map((slot, index) => {
            const selected = index === selectedIndex;
            const active =
              activeChannelId !== null && activeChannelId === slot.id;
            const memberCount = slot.memberCount;
            const mutedCount = memberCount === null || memberCount === 0;

            return (
              <li
                key={slot.id}
                data-selected={selected ? "true" : undefined}
                aria-current={active ? "true" : undefined}
                title={slotTooltip(slot)}
                className={`flex h-[21px] items-center gap-1.5 rounded-sm border px-1 ${
                  selected
                    ? "border-zinc-100 bg-zinc-100 text-zinc-950"
                    : "border-[#27272a]/70 bg-[#09090b]/60 text-zinc-200"
                }`}
              >
                <kbd
                  className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-[3px] border text-[9px] leading-none ${
                    selected
                      ? "border-zinc-400 bg-zinc-950 text-zinc-100"
                      : "border-[#27272a] bg-zinc-900/80 text-zinc-300"
                  }`}
                >
                  {slotKeyLabel(index)}
                </kbd>

                <span
                  className="flex h-2 w-1.5 shrink-0 items-center justify-center"
                  aria-hidden="true"
                >
                  {active && (
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        selected ? "bg-zinc-900" : "bg-zinc-100"
                      }`}
                    />
                  )}
                </span>

                <span className="flex min-w-0 flex-1 flex-col justify-center gap-[1px]">
                  <span className="truncate text-[10px] leading-[11px]">
                    #{slot.name}
                  </span>
                  {source === "recent" && slot.guildName && (
                    <span
                      className={`truncate text-[8px] leading-[8px] ${
                        selected ? "text-zinc-600" : "text-zinc-500"
                      }`}
                    >
                      {slot.guildName}
                    </span>
                  )}
                </span>

                <span
                  className={`flex shrink-0 items-center gap-0.5 text-[9.5px] leading-none tabular-nums ${
                    mutedCount
                      ? selected
                        ? "text-zinc-500"
                        : "text-zinc-600"
                      : selected
                        ? "text-zinc-900"
                        : "text-zinc-100"
                  }`}
                >
                  <Users size={10} className="shrink-0" aria-hidden="true" />
                  <span>{memberCount ?? "–"}</span>
                </span>

                {selected && (
                  <span className="shrink-0 text-[8px] uppercase leading-none tracking-wider text-zinc-700">
                    join
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}

      <p className="mt-1 flex flex-wrap items-center gap-x-1 text-[8.5px] leading-none text-zinc-500">
        <span>
          <span className="text-zinc-300">Enter</span> join
        </span>
        <span>·</span>
        <span>
          <span className="text-zinc-300">Shift+↑↓</span> order
        </span>
        <span>·</span>
        <span>
          <span className="text-zinc-300">Del</span> hide
        </span>
        <span>·</span>
        <span>
          <span className="text-zinc-300">U</span> restore
        </span>
      </p>
    </div>
  );
}
