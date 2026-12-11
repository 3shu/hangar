import type { Environment, ServerInput_Deserialize, Server_Serialize } from "../../bindings";

/** Estado del formulario: todo texto, como lo dan los <input>. */
export interface Form {
  name: string;
  mode: "alias" | "host";
  alias: string;
  host: string;
  port: string;
  user: string;
  environment: Environment;
  favorite: boolean;
  notes: string;
}

export const emptyForm: Form = {
  name: "",
  mode: "alias",
  alias: "",
  host: "",
  port: "",
  user: "",
  environment: "development",
  favorite: false,
  notes: "",
};

export function fromServer(s: Server_Serialize): Form {
  const t = s.target;
  return {
    ...emptyForm,
    name: s.name,
    environment: s.environment,
    favorite: s.favorite,
    notes: s.notes,
    ...(t.kind === "alias"
      ? { mode: "alias", alias: t.alias }
      : { mode: "host", host: t.host, port: t.port?.toString() ?? "", user: t.user ?? "" }),
  };
}

/** `null` si el puerto no es un número 1-65535. El resto lo valida Rust. */
export function toInput(f: Form): ServerInput_Deserialize | null {
  const port = f.port.trim();
  if (port && !(/^\d+$/.test(port) && +port >= 1 && +port <= 65535)) return null;
  return {
    name: f.name,
    environment: f.environment,
    favorite: f.favorite,
    notes: f.notes,
    target:
      f.mode === "alias"
        ? { kind: "alias", alias: f.alias }
        : { kind: "host", host: f.host, port: port ? +port : null, user: f.user.trim() || null },
  };
}
