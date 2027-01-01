import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { OverlayHud } from "./components/OverlayHud";
import { SettingsWindow } from "./components/SettingsWindow";
import { useOverlayBridge } from "./hooks/useOverlayBridge";

type WindowKind = "main" | "settings";

/**
 * Routes by Tauri window label: `settings` renders the interactive Settings
 * window, `main` renders the transparent click-through overlay. Outside Tauri
 * (`npm run dev` in a browser) `getCurrentWindow()` is unavailable, so the
 * `?window=settings` query param is honored and everything else falls back to
 * the overlay for preview.
 */
function resolveWindowKind(): WindowKind {
  if (isTauri()) {
    try {
      if (getCurrentWindow().label === "settings") return "settings";
    } catch {
      // Fall through to query-param / default routing.
    }
  }
  const query = new URLSearchParams(window.location.search).get("window");
  return query === "settings" ? "settings" : "main";
}

function OverlayApp() {
  const {
    commandMode,
    channels,
    discord,
    hudVisible,
    hookStatus,
    accessibility,
    progress,
    lastAction,
    toast,
    toastProgress,
    miniChat,
    pinnedChatVisible,
    textInput,
    textInputWindowFocused,
    lastSendResult,
    chatScroll,
    pinnedChatHeightPreset,
  } = useOverlayBridge();

  return (
    <OverlayHud
      commandMode={commandMode}
      channels={channels}
      discord={discord}
      hudVisible={hudVisible}
      hookStatus={hookStatus}
      accessibility={accessibility}
      progress={progress}
      toast={toast}
      toastProgress={toastProgress}
      miniChat={miniChat}
      pinnedChatVisible={pinnedChatVisible}
      textInput={textInput}
      textInputWindowFocused={textInputWindowFocused}
      lastSendResult={lastSendResult}
      lastAction={lastAction}
      chatScroll={chatScroll}
      pinnedChatHeightPreset={pinnedChatHeightPreset}
    />
  );
}

function App() {
  return resolveWindowKind() === "settings" ? <SettingsWindow /> : <OverlayApp />;
}

export default App;
