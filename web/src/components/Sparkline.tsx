interface SparklineProps {
  values: number[];
  width?: number;
  height?: number;
}

export function Sparkline({ values, width = 76, height = 22 }: SparklineProps) {
  const clean = (values || []).filter((v) => Number.isFinite(v) && v > 0);
  if (clean.length < 2) {
    return <span className="text-xs text-[#9c8d77]">--</span>;
  }

  const min = Math.min(...clean);
  const max = Math.max(...clean);
  const span = max - min || 1;
  const pad = 2;

  const pts = clean
    .map((val, idx) => {
      const x = pad + (idx / (clean.length - 1)) * (width - pad * 2);
      const y = height - pad - ((val - min) / span) * (height - pad * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  const delta = clean[clean.length - 1] - clean[0];
  const stroke =
    delta > clean[0] * 0.015
      ? '#4ade80'
      : delta < -clean[0] * 0.015
        ? '#f87171'
        : '#e3c47a';

  return (
    <svg
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      className="inline-block align-middle"
    >
      <polyline
        fill="none"
        stroke={stroke}
        strokeWidth="1.75"
        strokeLinecap="round"
        strokeLinejoin="round"
        points={pts}
      />
    </svg>
  );
}
