export type RealtimeBi = { idx: number; begin_time: number; end_time: number; begin_price: number; end_price: number; is_up: boolean; is_sure: boolean };
export type RealtimeZs = { idx: number; begin_time: number; end_time: number; low: number; high: number; is_sure: boolean };
export type RealtimeBsp = { time: number; price: number; is_buy: boolean; is_segment: boolean; kind: string };
export type RealtimeResult = { symbol: string; resolution: string; version: number; bars: Array<{ time: number; open: number; high: number; low: number; close: number; volume: number }>; bis: RealtimeBi[]; zss: RealtimeZs[]; bsps: RealtimeBsp[] };

const REALTIME_URL = process.env.NEXT_PUBLIC_CHAN_REALTIME_WS_URL ?? "";

export function subscribeChanRealtime(
  symbol: string,
  resolution: string,
  onResult: (result: RealtimeResult) => void,
  onError?: (message: string) => void,
): () => void {
  if (!REALTIME_URL) {
    onError?.("NEXT_PUBLIC_CHAN_REALTIME_WS_URL is not configured");
    return () => {};
  }
  const url = new URL(REALTIME_URL);
  url.searchParams.set("symbol", symbol.trim().toUpperCase().split(":").at(-1) ?? symbol);
  url.searchParams.set("resolution", resolution);
  url.searchParams.set("count", "1000");
  const socket = new WebSocket(url);
  socket.addEventListener("message", (event: MessageEvent<string>) => {
    try {
      const payload = JSON.parse(event.data) as RealtimeResult & { type?: string; message?: string };
      if (payload.type === "error") onError?.(payload.message ?? "Realtime Chan error");
      else if (Array.isArray(payload.bars)) onResult(payload);
    } catch { onError?.("Invalid realtime Chan response"); }
  });
  socket.addEventListener("error", () => onError?.("Realtime Chan WebSocket error"));
  return () => { if (socket.readyState < WebSocket.CLOSING) socket.close(1000, "study removed"); };
}
