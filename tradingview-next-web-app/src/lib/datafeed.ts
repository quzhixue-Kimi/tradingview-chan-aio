import { filterUsRthBars, NY_TZ, RTH_SESSION, type OhlcvBar } from "./market-session";
import { isCryptoSymbol, parseTimeToUnixMs } from "./offline-utils";
import { fetchChanAnalyze, isChanSupportedResolution } from "./chan-api";
import { fetchTvHistory, subscribeTvBars, unsubscribeTvBars } from "./tv-ws-feed";

// Approximate real-time intraday resolutions use the shared TV WebSocket feed.
export const SUPPORTED_RESOLUTIONS = ["3", "15", "30", "60"] as const;

export type SupportedResolution = (typeof SUPPORTED_RESOLUTIONS)[number];

// Resolutions served by tv-ws-server.
export const TV_FEED_RESOLUTIONS = SUPPORTED_RESOLUTIONS;

export type TvFeedResolution = (typeof TV_FEED_RESOLUTIONS)[number];

export const RESOLUTION_LABELS: Record<SupportedResolution, string> = {
  "3": "3m",
  "15": "15m",
  "30": "30m",
  "60": "1H",
};

export function isSupportedResolution(
  resolution: string,
): resolution is SupportedResolution {
  return SUPPORTED_RESOLUTIONS.includes(resolution as SupportedResolution);
}

export function isTvFeedResolution(
  resolution: SupportedResolution,
): resolution is TvFeedResolution {
  return TV_FEED_RESOLUTIONS.includes(resolution as TvFeedResolution);
}

type TradingViewBar = OhlcvBar;

type HistoricalBarsEntry = {
  bars: TradingViewBar[];
  promise?: Promise<TradingViewBar[]>;
};

const historicalBarsCache = new Map<string, HistoricalBarsEntry>();

type DatafeedConfiguration = {
  supported_resolutions: readonly string[];
  supports_group_request: boolean;
  supports_marks: boolean;
  supports_search: boolean;
  supports_timescale_marks: boolean;
  supports_time: boolean;
};

type SymbolInfo = {
  ticker: string;
  name: string;
  full_name: string;
  description: string;
  type: string;

  session: string;
  timezone: string;

  exchange: string;
  listed_exchange: string;

  minmov: number;
  pricescale: number;
  volume_precision: number;

  has_intraday: boolean;
  intraday_multipliers: readonly string[];

  has_daily: boolean;
  supported_resolutions: readonly string[];

  data_status: "streaming";
};

type PeriodParams = {
  from: number;
  to: number;
  countBack: number;
  firstDataRequest: boolean;
};

type HistoryMetadata = {
  noData: boolean;
};

type HistoryCallback = (bars: TradingViewBar[], meta: HistoryMetadata) => void;

type ErrorCallback = (reason: string) => void;

type RealtimeCallback = (bar: TradingViewBar) => void;

type ResetCacheCallback = () => void;

type SearchSymbolResult = {
  symbol: string;
  full_name: string;
  description: string;
  exchange: string;
  ticker: string;
  type: string;
};

const DEFAULT_SYMBOL = "QQQ";
const DEFAULT_EXCHANGE = "NASDAQ";


function normalizeSymbol(symbol: string): string {
  const normalized = symbol.trim().toUpperCase();

  if (!normalized) {
    return DEFAULT_SYMBOL;
  }

  if (normalized.includes(":")) {
    return normalized.split(":").at(-1) ?? normalized;
  }

  return normalized;
}

function analyzeHistoryCacheKey(
  ticker: string,
  resolution: SupportedResolution,
): string {
  return `${ticker}:${resolution}`;
}

async function fetchAnalyzeHistory(
  ticker: string,
  resolution: SupportedResolution,
): Promise<TradingViewBar[]> {
  const key = analyzeHistoryCacheKey(ticker, resolution);
  const cached = historicalBarsCache.get(key);
  if (cached) {
    if (cached.promise) return cached.promise;
    if (cached.bars.length > 0) return cached.bars;
  }

  if (!isChanSupportedResolution(resolution)) {
    throw new Error(`Historical Chan data is not available for resolution ${resolution}`);
  }

  const entry: HistoricalBarsEntry = { bars: [] };
  const request = fetchChanAnalyze(ticker, resolution)
    .then((data) => {
      const isUtc = isCryptoSymbol(ticker);
      const bars = data.raw_kline_list
        .map((item) => ({
          time: parseTimeToUnixMs(item.time, isUtc),
          open: item.open,
          high: item.high,
          low: item.low,
          close: item.close,
          volume: item.volume ?? 0,
        }))
        .filter((bar) => Number.isFinite(bar.time))
        .sort((left, right) => left.time - right.time);

      entry.bars = bars;
      entry.promise = undefined;
      return bars;
    })
    .catch((error: unknown) => {
      historicalBarsCache.delete(key);
      throw error;
    });

  entry.promise = request;
  historicalBarsCache.set(key, entry);
  return request;
}

function selectHistoricalBars(
  bars: TradingViewBar[],
  period: PeriodParams,
): TradingViewBar[] {
  const fromMs = period.from * 1_000;
  const toMs = period.to * 1_000;
  const inRange = bars.filter((bar) => bar.time >= fromMs && bar.time < toMs);

  if (inRange.length >= period.countBack || period.countBack <= 0) {
    return inRange;
  }

  const firstRangeTime = inRange[0]?.time ?? toMs;
  const earlier = bars.filter((bar) => bar.time < firstRangeTime);
  const needed = period.countBack - inRange.length;
  return [...earlier.slice(-needed), ...inRange];
}

function makeSymbolInfo(symbolName: string): SymbolInfo {
  const ticker = normalizeSymbol(symbolName);

  return {
    ticker,
    name: ticker,
    full_name: `${DEFAULT_EXCHANGE}:${ticker}`,
    description: ticker,
    type: "stock",

    timezone: NY_TZ,
    session: RTH_SESSION,

    exchange: DEFAULT_EXCHANGE,
    listed_exchange: DEFAULT_EXCHANGE,

    minmov: 1,
    pricescale: 100,
    volume_precision: 0,

    has_intraday: true,
    intraday_multipliers: SUPPORTED_RESOLUTIONS,

    has_daily: false,
    supported_resolutions: SUPPORTED_RESOLUTIONS,

    data_status: "streaming",
  };
}

export function createTvDatafeed() {
  return {
    onReady(callback: (config: DatafeedConfiguration) => void): void {
      window.setTimeout(() => {
        callback({
          supported_resolutions: SUPPORTED_RESOLUTIONS,
          supports_group_request: false,
          supports_marks: false,
          supports_search: true,
          supports_timescale_marks: false,
          supports_time: true,
        });
      }, 0);
    },

    searchSymbols(
      userInput: string,
      _exchange: string,
      _symbolType: string,
      onResultReadyCallback: (symbols: SearchSymbolResult[]) => void,
    ): void {
      const ticker = normalizeSymbol(userInput);

      if (!ticker) {
        onResultReadyCallback([]);
        return;
      }

      onResultReadyCallback([
        {
          symbol: ticker,
          full_name: `${DEFAULT_EXCHANGE}:${ticker}`,
          description: ticker,
          exchange: DEFAULT_EXCHANGE,
          ticker,
          type: "stock",
        },
      ]);
    },

    resolveSymbol(
      symbolName: string,
      onSymbolResolvedCallback: (symbolInfo: SymbolInfo) => void,
      onResolveErrorCallback: (reason: string) => void,
    ): void {
        window.setTimeout(() => {
        try {
          onSymbolResolvedCallback(makeSymbolInfo(symbolName));
        } catch (error) {
          onResolveErrorCallback(
            error instanceof Error ? error.message : String(error),
          );
        }
      }, 0);
    },

    async getBars(
      symbolInfo: SymbolInfo,
      resolution: string,
      periodParams: PeriodParams,
      onHistoryCallback: HistoryCallback,
      onErrorCallback: ErrorCallback,
    ): Promise<void> {
      try {
        if (!isSupportedResolution(resolution)) {
          onErrorCallback(
            `Unsupported resolution: ${resolution}. ` +
              `Supported: ${SUPPORTED_RESOLUTIONS.join(", ")}`,
          );
          return;
        }

        const symbol = normalizeSymbol(symbolInfo.ticker);

        if (!isChanSupportedResolution(resolution) && !periodParams.firstDataRequest) {
          onHistoryCallback([], { noData: true });
          return;
        }

        const tvBars = isChanSupportedResolution(resolution)
          ? await fetchAnalyzeHistory(symbol, resolution)
          : filterUsRthBars(
              await fetchTvHistory(symbol, resolution, periodParams.countBack),
            );
        const barsForWindow = selectHistoricalBars(tvBars, periodParams);

        console.info(isChanSupportedResolution(resolution) ? "[Chan API history]" : "[TV WS bars]", {
          symbol,
          resolution,
          countBack: periodParams.countBack,
          rthBarsAvailable: tvBars.length,
          barsReturned: barsForWindow.length,
          firstDataRequest: periodParams.firstDataRequest,
        });

        onHistoryCallback(barsForWindow, {
          noData: barsForWindow.length === 0,
        });
      } catch (error) {
        onErrorCallback(error instanceof Error ? error.message : String(error));
      }
    },

    /**
     * Charting Library 在需要当前 symbol/resolution 实时 bar 时调用。
     *
     * TV WebSocket resolutions receive complete bar updates from the server.
     */
    subscribeBars(
      symbolInfo: SymbolInfo,
      resolution: string,
      onRealtimeCallback: RealtimeCallback,
      subscriberUID: string,
      onResetCacheNeededCallback?: ResetCacheCallback,
    ): void {
      if (!isSupportedResolution(resolution)) {
        console.warn(
          "[TradingView] unsupported realtime resolution",
          resolution,
        );
        return;
      }

      const symbol = normalizeSymbol(symbolInfo.ticker);

      console.info("[TradingView] subscribeBars", {
        symbol,
        resolution,
        subscriberUID,
      });

      subscribeTvBars(
        subscriberUID,
        symbol,
        resolution,
        onRealtimeCallback,
        onResetCacheNeededCallback,
      );
    },

    unsubscribeBars(subscriberUID: string): void {
      console.info("[TradingView] unsubscribeBars", {
        subscriberUID,
      });

      unsubscribeTvBars(subscriberUID);
    },
  };
}
