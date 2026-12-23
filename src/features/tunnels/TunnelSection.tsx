import { useState } from "react";
import { commands, type TunnelKind, type TunnelState } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { Status, type Tone } from "../shell/icons";
import { describeTunnel, emptyTunnel, fromTunnel, toInput, type TunnelForm } from "./form";
import type { TunnelsData } from "./useTunnels";

const KINDS: TunnelKind[] = ["local", "remote", "dynamic"];

const TONE: Record<TunnelState["kind"], Tone> = {
  active: "on",
  starting: "busy",
  retrying: "busy",
  failed: "error",
  stopped: "off",
};

function stateText(s: TunnelState): string {
  switch (s.kind) {
    case "retrying":
      const why = describeMsg(s.error);
      return `${t.tunnelState.retrying(s.attempt)}${why ? `: ${why}` : ""}`;
    case "failed":
      return `${t.tunnelState.failed}: ${describeMsg(s.error)}`;
    default:
      return t.tunnelState[s.kind];
  }
}

/** Túneles del servidor seleccionado (spec 7.4). Va dentro de `BottomPanel`, con `key` por servidor. */
export function TunnelSection({ serverId, data }: { serverId: number; data: TunnelsData }) {
  const tunnels = data.tunnels.filter((x) => x.serverId === serverId);
  // `id: null` = alta nueva.
  const [editing, setEditing] = useState<{ id: number | null; form: TunnelForm } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const run = async (action: () => Promise<unknown>) => {
    setNotice(null);
    try {
      await action();
      await data.refresh();
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const save = () => {
    if (!editing) return;
    const input = toInput(serverId, editing.form);
    if (!input) return setNotice(t.tunnelBadPort);
    run(async () => {
      if (editing.id === null) await commands.tunnelCreate(input);
      else await commands.tunnelUpdate(editing.id, input);
      setEditing(null);
    });
  };

  const set = (patch: Partial<TunnelForm>) => setEditing((e) => e && { ...e, form: { ...e.form, ...patch } });
  const f = editing?.form;

  return (
    <>
      <div className="pane-head">
        <h2>{t.tunnels}</h2>
        {!editing && (
          <button type="button" className="btn small" onClick={() => setEditing({ id: null, form: emptyTunnel })}>
            {t.tunnelAdd}
          </button>
        )}
      </div>
      {!f && (
        <ul className="rows">
          {tunnels.length === 0 && <li className="hint">{t.tunnelNone}</li>}
          {tunnels.map((x) => {
            const idle = x.state.kind === "stopped" || x.state.kind === "failed";
            const failed = x.state.kind === "failed";
            return (
              <li key={x.id}>
                <span className="name">
                  <Status tone={TONE[x.state.kind]} />
                  <span className="ellipsis" title={x.name}>
                    {x.name}
                  </span>
                </span>
                <span className={failed ? "state error-text" : "state"}>{stateText(x.state)}</span>
                <span className="mono grow">{describeTunnel(x, t.tunnelRemote)}</span>
                <span className="actions">
                  {idle && (
                    <button type="button" className="btn small" onClick={() => run(() => commands.tunnelStart(x.id))}>
                      {t.tunnelStart}
                    </button>
                  )}
                  {x.state.kind !== "stopped" && (
                    <button type="button" className="btn small" onClick={() => run(() => commands.tunnelStop(x.id))}>
                      {t.tunnelStop}
                    </button>
                  )}
                  {idle && (
                    <>
                      <button
                        type="button"
                        className="btn small"
                        onClick={() => setEditing({ id: x.id, form: fromTunnel(x) })}
                      >
                        {t.tunnelEdit}
                      </button>
                      <button type="button" className="btn small" onClick={() => run(() => commands.tunnelDelete(x.id))}>
                        {t.tunnelDelete}
                      </button>
                    </>
                  )}
                </span>
              </li>
            );
          })}
        </ul>
      )}

      {f && (
        <form
          className="form"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <div className="row wrap">
          <label>
            {t.tunnelName}
            <input value={f.name} onChange={(e) => set({ name: e.target.value })} required maxLength={64} />
          </label>
          <label>
            {t.tunnelKindLabel}
            <select value={f.kind} onChange={(e) => set({ kind: e.target.value as TunnelKind })}>
              {KINDS.map((k) => (
                <option key={k} value={k}>
                  {t.tunnelKind[k]}
                </option>
              ))}
            </select>
          </label>
          <label className="w-port">
            {t.tunnelListenPort}
            <input
              value={f.listenPort}
              onChange={(e) => set({ listenPort: e.target.value })}
              placeholder="15432"
              inputMode="numeric"
              required
            />
          </label>
          {f.kind !== "dynamic" && (
            <>
              <label>
                {t.tunnelTargetHost}
                <input value={f.targetHost} onChange={(e) => set({ targetHost: e.target.value })} placeholder="localhost" required />
              </label>
              <label className="w-port">
                {t.tunnelTargetPort}
                <input
                  value={f.targetPort}
                  onChange={(e) => set({ targetPort: e.target.value })}
                  placeholder="5432"
                  inputMode="numeric"
                  required
                />
              </label>
            </>
          )}
          </div>
          <div className="actions">
            <button type="submit" className="btn primary">
              {t.save}
            </button>
            <button type="button" className="btn" onClick={() => setEditing(null)}>
              {t.cancel}
            </button>
          </div>
        </form>
      )}
      {(notice ?? data.error) && (
        <p role="alert" className="error">
          {notice ?? t.error(data.error!)}
        </p>
      )}
    </>
  );
}
