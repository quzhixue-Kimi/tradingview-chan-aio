/**
 * 实时缠论 WebSocket 客户端。
 *
 * 服务端（chan-core `realtime_api`）用 TwelveData tick 聚合成 3 分钟 K 线，
 * 增量计算笔 / 中枢 / 买卖点，并把结果按与离线 `/api/chan/analyze`
 * 完全相同的字段推回来，方便前端复用 `drawChanTheory`。
 *
 * 只支持 3 分钟周期；其它周期仍使用离线全量结果。
 */

import type { BiItem, BspItem, KLineItem, ZsItem } from "./chan-api";

export type RealtimeChanResult = {
  symbol: string;
  resolution: string;
  version: number;
  raw_kline_list: KLineItem[];
  bi_list: BiItem[];
  zs_list: ZsItem[];
  bsp_list: BspItem[];
};

type RealtimeErrorPayload = { type: "error"; message?: string };
type RealtimeStatusPayload = { type: "status"; status?: string; message?: string };

const REALTIME_URL = process.env.NEXT_PUBLIC_CHAN_REALTIME_WS_URL ?? "";

const RECONNECT_INITIAL_DELAY_MS = 1_000;
const RECONNECT_MAX_DELAY_MS = 30_000;

function toTicker(symbol: string): string {
  const upper = symbol.trim().toUpperCase();
  const bare = upper.includes(":") ? (upper.split(":").at(-1) ?? upper) : upper;
  return bare.split(".")[0];
}

/**
 * 订阅指定 symbol 的实时缠论结果。
 *
 * 返回一个取消函数：组件卸载或切换 symbol 时必须调用。
 * 内部带自动重连，断线后按指数退避恢复。
 */
export function subscribeChanRealtime(
  symbol: string,
  resolution: string,
  onResult: (result: RealtimeChanResult) => void,
  onError?: (message: string) => void,
): () => void {
  if (!REALTIME_URL) {
    onError?.("NEXT_PUBLIC_CHAN_REALTIME_WS_URL is not configured");
    return () => {};
  }

  const url = new URL(REALTIME_URL);
  url.searchParams.set("symbol", toTicker(symbol));
  url.searchParams.set("resolution", resolution);

  let closed = false;
  let socket: WebSocket | null = null;
  let reconnectTimer: number | null = null;
  let reconnectDelayMs = RECONNECT_INITIAL_DELAY_MS;

  const scheduleReconnect = () => {
    if (closed || reconnectTimer !== null) return;
    const delay = reconnectDelayMs;
    reconnectDelayMs = Math.min(reconnectDelayMs * 2, RECONNECT_MAX_DELAY_MS);
    reconnectTimer = window.setTimeout(() => {
      reconnectTimer = null;
      connect();
    }, delay);
  };

  const handleMessage = (event: MessageEvent<string>) => {
    console.log("[Chan Realtime] received message:", event.data.substring(0, 500));
    
    let payload: RealtimeChanResult | RealtimeErrorPayload | RealtimeStatusPayload;
    try {
      payload = JSON.parse(event.data) as
        | RealtimeChanResult
        | RealtimeErrorPayload
        | RealtimeStatusPayload;
    } catch {
      onError?.("Invalid realtime Chan response");
      return;
    }

    if ((payload as { type?: string }).type === "error") {
      onError?.((payload as RealtimeErrorPayload).message ?? "Realtime Chan error");
      return;
    }

    // 心跳 / 状态消息忽略。
    if ((payload as { type?: string }).type === "status") return;

    const result = payload as RealtimeChanResult;
    console.log("[Chan Realtime] parsed result:", {
      symbol: result.symbol,
      resolution: result.resolution,
      version: result.version,
      bi_count: result.bi_list?.length,
      zs_count: result.zs_list?.length,
      bsp_count: result.bsp_list?.length,
      is_array: Array.isArray(result.bi_list),
    });
    
    if (Array.isArray(result.bi_list)) {
      console.log("[Chan Realtime] calling onResult with", result.bi_list.length, "bis");
      onResult(result);
    } else {
      console.warn("[Chan Realtime] bi_list is not an array:", result.bi_list);
    }
  };

  const connect = () => {
    if (closed) return;

    let next: WebSocket;
    try {
      next = new WebSocket(url);
    } catch (error) {
      onError?.(error instanceof Error ? error.message : String(error));
      scheduleReconnect();
      return;
    }
    socket = next;

    next.addEventListener("open", () => {
      reconnectDelayMs = RECONNECT_INITIAL_DELAY_MS;
      console.info("[Chan Realtime] connected", { symbol: toTicker(symbol), resolution });
    });

    next.addEventListener("message", handleMessage);

    next.addEventListener("error", () => {
      // 浏览器不提供错误细节，统一交给 close 处理。
      console.warn("[Chan Realtime] socket error");
    });

    next.addEventListener("close", (event) => {
      if (socket === next) socket = null;
      if (closed) return;
      console.warn("[Chan Realtime] closed", {
        code: event.code,
        reason: event.reason,
        wasClean: event.wasClean,
      });
      scheduleReconnect();
    });
  };

  connect();

  return () => {
    closed = true;
    if (reconnectTimer !== null) {
      window.clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    if (socket && socket.readyState < WebSocket.CLOSING) {
      socket.close(1000, "study removed");
    }
    socket = null;
  };
}
