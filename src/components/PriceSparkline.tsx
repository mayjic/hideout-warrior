import { formatNumber } from '@/lib/format';

export interface PriceSparklineProps {
  values: number[];
  positive?: boolean;
  mode?: 'inline' | 'chart';
  unitLabel?: string;
}

export function PriceSparkline({
  values,
  positive = true,
  mode = 'inline',
  unitLabel = '',
}: PriceSparklineProps) {
  const clean = values.filter((v) => Number.isFinite(v) && v > 0);
  const stroke = positive ? '#34d399' : '#f87171';

  if (mode === 'inline') {
    const w = 72;
    const h = 22;
    if (clean.length < 2) {
      return (
        <svg width={w} height={h} className="overflow-visible">
          <line x1={2} y1={h / 2} x2={w - 2} y2={h / 2} stroke="#3f3f46" strokeWidth={1.5} />
        </svg>
      );
    }
    const min = Math.min(...clean);
    const max = Math.max(...clean);
    const span = Math.max(1e-9, max - min);
    const pts = clean
      .map((v, i) => {
        const x = 2 + (i / (clean.length - 1)) * (w - 4);
        const y = h - 3 - ((v - min) / span) * (h - 6);
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');
    return (
      <svg width={w} height={h} className="overflow-visible">
        <polyline
          fill="none"
          stroke={stroke}
          strokeWidth={1.75}
          strokeLinecap="round"
          strokeLinejoin="round"
          points={pts}
        />
      </svg>
    );
  }

  const w = 520;
  const h = 140;
  if (clean.length < 2) {
    return (
      <div className="mono flex h-[140px] items-center justify-center rounded-[9px] border border-[#27272a] bg-[#0c0c0e] text-[12px] text-[#71717a]">
        Not enough hourly snapshots yet for a price chart.
      </div>
    );
  }

  const min = Math.min(...clean);
  const max = Math.max(...clean);
  const span = Math.max(1e-9, max - min);
  const last = clean[clean.length - 1];
  const pts = clean
    .map((v, i) => {
      const x = 8 + (i / (clean.length - 1)) * (w - 16);
      const y = h - 14 - ((v - min) / span) * (h - 28);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  return (
    <div className="rounded-[9px] border border-[#27272a] bg-[#0c0c0e] p-3">
      <div className="mono mb-2 flex items-center justify-between text-[11px] text-[#a1a1aa]">
        <span>Min: {formatNumber(min, 3)} {unitLabel}</span>
        <span className={positive ? 'text-[#34d399]' : 'text-[#f87171]'}>
          Latest: {formatNumber(last, 3)} {unitLabel}
        </span>
        <span>Max: {formatNumber(max, 3)} {unitLabel}</span>
      </div>
      <svg viewBox={`0 0 ${w} ${h}`} className="h-[130px] w-full">
        <line x1={8} y1={h / 2} x2={w - 8} y2={h / 2} stroke="#27272a" strokeDasharray="3 3" />
        <polyline
          fill="none"
          stroke={stroke}
          strokeWidth={2.2}
          strokeLinecap="round"
          strokeLinejoin="round"
          points={pts}
        />
      </svg>
    </div>
  );
}
