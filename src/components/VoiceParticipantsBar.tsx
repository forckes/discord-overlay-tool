import { MonitorUp } from "lucide-react";
import {
  VOICE_AVATAR_VISIBLE_SLOTS,
  type VoiceParticipant,
} from "../lib/tauri-bridge";

export interface VoiceParticipantsBarProps {
  participants: VoiceParticipant[];
}

/**
 * Click-through 240 px strip of currently speaking users only (no silent
 * users, no names). Avatar slots are 24 px full-color circles with an emerald
 * speaking ring; streamers get a crisp monitor chip pinned to the avatar's top
 * right corner.
 *
 * At most `VOICE_AVATAR_VISIBLE_SLOTS` (6) slots render inside the 240 px row:
 * 6 or fewer speakers show every avatar, more than 6 show the first 5 avatars
 * plus a 6th circular `+N` pill carrying the exact remaining count. The
 * `h-7 w-60` container is always rendered while in voice so the HUD never
 * jumps when nobody speaks.
 */
export function VoiceParticipantsBar({
  participants,
}: VoiceParticipantsBarProps) {
  const speakers = participants.filter(
    (participant) => participant.speaking === true,
  );

  const overflowCount =
    speakers.length > VOICE_AVATAR_VISIBLE_SLOTS
      ? speakers.length - (VOICE_AVATAR_VISIBLE_SLOTS - 1)
      : 0;
  const visible =
    overflowCount > 0
      ? speakers.slice(0, VOICE_AVATAR_VISIBLE_SLOTS - 1)
      : speakers;

  return (
    <div
      aria-label={`${speakers.length} active speaker${speakers.length === 1 ? "" : "s"}`}
      className="pointer-events-none flex h-7 w-60 shrink-0 items-center gap-1 overflow-hidden px-1"
    >
      {visible.map((participant) => {
        const initial =
          participant.username.trim().charAt(0).toUpperCase() || "?";
        const avatarClass =
          "h-6 w-6 rounded-full object-cover ring-2 ring-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.6)]";

        return (
          <span
            key={participant.id}
            className="relative inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full"
            title={participant.username}
            aria-label={`${participant.username} speaking${participant.streaming ? ", sharing screen" : ""}`}
          >
            {participant.avatarUrl ? (
              <img
                src={participant.avatarUrl}
                alt=""
                loading="lazy"
                referrerPolicy="no-referrer"
                draggable={false}
                className={`${avatarClass} bg-zinc-900`}
              />
            ) : (
              <span
                aria-hidden="true"
                className={`${avatarClass} inline-flex items-center justify-center border border-emerald-300 bg-zinc-800 font-mono text-[9px] font-semibold text-zinc-50`}
              >
                {initial}
              </span>
            )}
            {participant.streaming && (
              <span
                aria-label="Screen sharing"
                className="absolute -right-0.5 -top-0.5 inline-flex h-[11px] w-[11px] items-center justify-center rounded-[3px] border border-zinc-950 bg-emerald-400 text-zinc-950 shadow-sm"
                title="Screen sharing"
              >
                <MonitorUp size={8} strokeWidth={2.5} aria-hidden="true" />
              </span>
            )}
          </span>
        );
      })}
      {overflowCount > 0 && (
        <span
          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full border border-emerald-500/70 bg-emerald-950/80 font-mono text-[9px] font-semibold leading-none text-emerald-300"
          title={`+${overflowCount} more speaker${overflowCount === 1 ? "" : "s"}`}
          aria-label={`${overflowCount} more active speaker${overflowCount === 1 ? "" : "s"}`}
        >
          +{overflowCount}
        </span>
      )}
    </div>
  );
}
