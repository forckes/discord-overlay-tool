import { OverlayHud } from "./components/OverlayHud";
import { useOverlayBridge } from "./hooks/useOverlayBridge";

function App() {
  const { commandMode, hookStatus, remainingMs, progress, lastAction } = useOverlayBridge();

  return (
    <OverlayHud
      commandMode={commandMode}
      hookStatus={hookStatus}
      remainingMs={remainingMs}
      progress={progress}
      lastAction={lastAction}
    />
  );
}

export default App;
