import { OverlayHud } from "./components/OverlayHud";
import { useOverlayBridge } from "./hooks/useOverlayBridge";

function App() {
  const { commandMode, discord, hudVisible, hookStatus, accessibility, remainingMs, progress } =
    useOverlayBridge();

  return (
    <OverlayHud
      commandMode={commandMode}
      discord={discord}
      hudVisible={hudVisible}
      hookStatus={hookStatus}
      accessibility={accessibility}
      remainingMs={remainingMs}
      progress={progress}
    />
  );
}

export default App;
