export interface CurrencyStyle {
  code: string;
  bgClass: string;
  textClass: string;
  borderClass: string;
}

const KNOWN_CURRENCIES: Record<string, CurrencyStyle> = {
  exalted: {
    code: 'EX',
    bgClass: 'bg-[#d4af37]/15',
    textClass: 'text-[#f6d573]',
    borderClass: 'border-[#d4af37]/35',
  },
  'exalted-orb': {
    code: 'EX',
    bgClass: 'bg-[#d4af37]/15',
    textClass: 'text-[#f6d573]',
    borderClass: 'border-[#d4af37]/35',
  },
  divine: {
    code: 'DIV',
    bgClass: 'bg-zinc-100/10',
    textClass: 'text-zinc-100',
    borderClass: 'border-zinc-100/30',
  },
  'divine-orb': {
    code: 'DIV',
    bgClass: 'bg-zinc-100/10',
    textClass: 'text-zinc-100',
    borderClass: 'border-zinc-100/30',
  },
  chaos: {
    code: 'CH',
    bgClass: 'bg-zinc-400/15',
    textClass: 'text-zinc-300',
    borderClass: 'border-zinc-400/30',
  },
  'chaos-orb': {
    code: 'CH',
    bgClass: 'bg-zinc-400/15',
    textClass: 'text-zinc-300',
    borderClass: 'border-zinc-400/30',
  },
  'simulacrum-splinter': {
    code: 'SS',
    bgClass: 'bg-indigo-400/15',
    textClass: 'text-indigo-300',
    borderClass: 'border-indigo-400/35',
  },
  'orb-of-annulment': {
    code: 'ANN',
    bgClass: 'bg-rose-400/15',
    textClass: 'text-rose-300',
    borderClass: 'border-rose-400/35',
  },
  annul: {
    code: 'ANN',
    bgClass: 'bg-rose-400/15',
    textClass: 'text-rose-300',
    borderClass: 'border-rose-400/35',
  },
  'vaal-orb': {
    code: 'VAAL',
    bgClass: 'bg-rose-500/15',
    textClass: 'text-rose-300',
    borderClass: 'border-rose-500/35',
  },
  'regal-orb': {
    code: 'REG',
    bgClass: 'bg-sky-400/15',
    textClass: 'text-sky-300',
    borderClass: 'border-sky-400/35',
  },
  'orb-of-alchemy': {
    code: 'ALC',
    bgClass: 'bg-amber-400/15',
    textClass: 'text-amber-300',
    borderClass: 'border-amber-400/35',
  },
  'orb-of-chance': {
    code: 'CHC',
    bgClass: 'bg-emerald-400/15',
    textClass: 'text-emerald-300',
    borderClass: 'border-emerald-400/35',
  },
};

const FALLBACK_PALETTE: Array<Omit<CurrencyStyle, 'code'>> = [
  { bgClass: 'bg-emerald-400/15', textClass: 'text-emerald-300', borderClass: 'border-emerald-400/35' },
  { bgClass: 'bg-indigo-400/15', textClass: 'text-indigo-300', borderClass: 'border-indigo-400/35' },
  { bgClass: 'bg-amber-400/15', textClass: 'text-amber-300', borderClass: 'border-amber-400/35' },
  { bgClass: 'bg-cyan-400/15', textClass: 'text-cyan-300', borderClass: 'border-cyan-400/35' },
  { bgClass: 'bg-fuchsia-400/15', textClass: 'text-fuchsia-300', borderClass: 'border-fuchsia-400/35' },
  { bgClass: 'bg-rose-400/15', textClass: 'text-rose-300', borderClass: 'border-rose-400/35' },
];

export function normalizeAssetKey(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

export function formatAssetName(assetId: string, displayName?: string): string {
  if (displayName && displayName.trim().length > 0) return displayName;
  if (!assetId) return 'Unknown Currency';
  return assetId
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => (part === 'of' ? 'of' : part.charAt(0).toUpperCase() + part.slice(1)))
    .join(' ');
}

export function getCurrencyStyle(assetId: string, displayName?: string): CurrencyStyle {
  const key = normalizeAssetKey(assetId || displayName || '');
  if (KNOWN_CURRENCIES[key]) return KNOWN_CURRENCIES[key];

  if (key.includes('exalt')) return KNOWN_CURRENCIES['exalted-orb'];
  if (key.includes('divine')) return KNOWN_CURRENCIES['divine-orb'];
  if (key.includes('chaos')) return KNOWN_CURRENCIES['chaos-orb'];
  if (key.includes('splinter')) return KNOWN_CURRENCIES['simulacrum-splinter'];
  if (key.includes('annul')) return KNOWN_CURRENCIES['orb-of-annulment'];
  if (key.includes('omen')) {
    return {
      code: 'OM',
      bgClass: 'bg-emerald-400/15',
      textClass: 'text-emerald-300',
      borderClass: 'border-emerald-400/35',
    };
  }

  const label = formatAssetName(assetId, displayName);
  const words = label.split(/\s+/).filter((w) => w.toLowerCase() !== 'of' && w.toLowerCase() !== 'orb');
  const code =
    words.length >= 2
      ? (words[0][0] + words[1][0]).toUpperCase()
      : (words[0] || label).slice(0, 3).toUpperCase();

  let hash = 0;
  for (let i = 0; i < key.length; i++) {
    hash = (hash * 31 + key.charCodeAt(i)) >>> 0;
  }
  const palette = FALLBACK_PALETTE[hash % FALLBACK_PALETTE.length];
  return { code, ...palette };
}

export function formatNumber(n: number, maxFractionDigits = 2): string {
  if (!Number.isFinite(n)) return '0';
  return new Intl.NumberFormat('en-US', {
    maximumFractionDigits: maxFractionDigits,
  }).format(n);
}

export function formatInt(n: number): string {
  if (!Number.isFinite(n)) return '0';
  return new Intl.NumberFormat('en-US', {
    maximumFractionDigits: 0,
  }).format(Math.round(n));
}

export function formatSigned(n: number, suffix = '', decimals = 1): string {
  if (!Number.isFinite(n)) return `0${suffix}`;
  const sign = n > 0 ? '+' : '';
  return `${sign}${formatNumber(n, decimals)}${suffix}`;
}

export function formatPct(n: number, signed = true): string {
  if (!Number.isFinite(n)) return '0.0%';
  const sign = signed && n > 0 ? '+' : '';
  return `${sign}${n.toFixed(1)}%`;
}

export function formatAge(timestampMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return 'Never';
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 60) return `${diffSec}s ago`;
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ${diffSec % 60}s ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ${mins % 60}m ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export function formatTimeShort(timestampMs: number): string {
  const d = new Date(timestampMs);
  return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below
  }
  try {
    const el = document.createElement('textarea');
    el.value = text;
    el.style.position = 'fixed';
    el.style.opacity = '0';
    document.body.appendChild(el);
    el.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(el);
    return ok;
  } catch {
    return false;
  }
}
