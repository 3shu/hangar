import type { ReachResult_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { IconButton, Status, type Tone } from "../shell/icons";

/** Resultado de Comprobar, o el error si no se pudo lanzar. */
export type Check = ReachResult_Serialize | { error: string };

interface Props {
  result: Check;
  onOpenTerminal: () => void;
  onDismiss: () => void;
}

export function ReachBanner({ result, onOpenTerminal, onDismiss }: Props) {
  if ("error" in result) {
    return (
      <div role="alert" className="banner error-text">
        <Status tone="error" />
        <p>{t.error(result.error)}</p>
        <IconButton name="close" label={t.dismiss} onClick={onDismiss} />
      </div>
    );
  }
  const { reach, detail, elapsedMs } = result;
  const danger = reach === "hostKeyChanged";
  const tone: Tone = reach === "ok" ? "on" : reach === "hostKeyUnknown" ? "busy" : "error";
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={danger ? "banner danger" : tone === "error" ? "banner error-text" : "banner"}
    >
      <Status tone={tone} />
      <div>
        <p className={danger ? "strong" : undefined}>
          {danger ? t.serverHostKeyDanger : t.reach[reach]} · {elapsedMs} ms
        </p>
        {danger && <p>{t.serverHostKeyDangerHint}</p>}
        {reach !== "ok" && detail && <p className="mono">{detail}</p>}
      </div>
      {reach === "hostKeyUnknown" && (
        <button type="button" className="btn primary" onClick={onOpenTerminal}>
          {t.serverOpenTerminalHostKey}
        </button>
      )}
      <IconButton name="close" label={t.dismiss} onClick={onDismiss} />
    </div>
  );
}
