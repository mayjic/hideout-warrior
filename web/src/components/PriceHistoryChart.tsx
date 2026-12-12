import { useEffect, useRef, useState } from 'react';
import {
  ColorType,
  createChart,
  HistogramSeries,
  LineSeries,
  type UTCTimestamp,
} from 'lightweight-charts';
import { fetchPairHistory } from '../lib/api';
import type { HistoryPoint } from '../types';

interface PriceHistoryChartProps {
  haveName: string;
  wantName: string;
  league?: string;
}

export function PriceHistoryChart({ haveName, wantName, league = '' }: PriceHistoryChartProps) {
  const [rangeHours, setRangeHours] = useState<24 | 168 | 720>(168);
  const [points, setPoints] = useState<HistoryPoint[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    fetchPairHistory(haveName, wantName, rangeHours, league)
      .then((res) => {
        if (!active) return;
        setPoints(res.points || []);
        setLoading(false);
      })
      .catch((err) => {
        if (!active) return;
        setError(err instanceof Error ? err.message : 'Failed to load history');
        setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [haveName, wantName, rangeHours, league]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || points.length === 0) return;

    const accent =
      getComputedStyle(document.documentElement).getPropertyValue('--accent').trim() || '#e0b85c';

    const chart = createChart(el, {
      layout: {
        background: { type: ColorType.Solid, color: '#080a0f' },
        textColor: '#9ca5b5',
        fontSize: 11,
      },
      grid: {
        vertLines: { color: '#1a1d26' },
        horzLines: { color: '#1a1d26' },
      },
      width: el.clientWidth,
      height: 190,
      rightPriceScale: { borderColor: '#262a36' },
      timeScale: { borderColor: '#262a36', timeVisible: true, secondsVisible: false },
    });

    const vwapSeries = chart.addSeries(LineSeries, {
      color: accent,
      lineWidth: 2,
      title: 'Rate',
    });
    const volSeries = chart.addSeries(HistogramSeries, {
      color: 'rgba(74, 222, 128, 0.35)',
      priceFormat: { type: 'volume' },
      priceScaleId: 'vol',
    });
    chart.priceScale('vol').applyOptions({
      scaleMargins: { top: 0.75, bottom: 0 },
    });

    vwapSeries.setData(
      points.map((p) => ({
        time: p.time as UTCTimestamp,
        value: p.rate,
      })),
    );
    volSeries.setData(
      points.map((p) => ({
        time: p.time as UTCTimestamp,
        value: p.volume_div,
      })),
    );
    chart.timeScale().fitContent();

    const onResize = () => {
      if (containerRef.current) {
        chart.applyOptions({ width: containerRef.current.clientWidth });
      }
    };
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      chart.remove();
    };
  }, [points]);

  return (
    <div className="rounded-lg border border-[#6e552c] bg-[#0d0b09] p-3 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="font-semibold text-[#e3c47a]">
          History: {haveName} &rarr; {wantName}
        </span>
        <div className="flex gap-1">
          {([
            [24, '24H'],
            [168, '7D'],
            [720, '30D'],
          ] as const).map(([hrs, lbl]) => (
            <button
              key={hrs}
              type="button"
              onClick={() => setRangeHours(hrs)}
              className={`rounded px-2 py-0.5 text-xs font-semibold cursor-pointer border ${
                rangeHours === hrs
                  ? 'border-[#e3c47a] bg-[#3b2d1c] text-[#f7e6b7]'
                  : 'border-[#4a3922] bg-[#16120f] text-[#9c8d77]'
              }`}
            >
              {lbl}
            </button>
          ))}
        </div>
      </div>

      {loading ? (
        <div className="h-[190px] flex items-center justify-center text-xs text-[#9c8d77]">
          Loading stored hourly snapshots...
        </div>
      ) : error ? (
        <div className="h-[190px] flex items-center justify-center text-xs text-[#f87171]">
          {error}
        </div>
      ) : points.length === 0 ? (
        <div className="h-[190px] flex items-center justify-center text-xs text-[#9c8d77]">
          No historical points recorded in SQLite yet for this pair.
        </div>
      ) : (
        <div ref={containerRef} className="w-full" />
      )}
    </div>
  );
}
