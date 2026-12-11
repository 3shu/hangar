/** Unidades UTF-16 por llamada a terminal_write: ≤ 768 KiB en UTF-8, bajo WRITE_MAX. */
const WRITE_CHUNK = 256 * 1024;

/** Trocea un pegado grande para terminal_write. */
export function chunks(data: string, size = WRITE_CHUNK): string[] {
  const out: string[] = [];
  for (let i = 0; i < data.length; ) {
    let end = Math.min(i + size, data.length);
    // No partir un par sustituto: un surrogate suelto no es UTF-8 válido.
    const last = data.charCodeAt(end - 1);
    if (end < data.length && end - 1 > i && last >= 0xd800 && last <= 0xdbff) end--;
    out.push(data.slice(i, end));
    i = end;
  }
  return out;
}
