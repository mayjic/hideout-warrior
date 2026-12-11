import { Info } from 'lucide-react';
import { Badge } from '@/components/ui/8bit/badge';
import { Card, CardContent } from '@/components/ui/8bit/card';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/8bit/tooltip';

export const SIGNAL_META: Record<
  string,
  {
    variant: 'default' | 'secondary' | 'destructive' | 'outline';
    colorClass: string;
    short: string;
    desc: string;
  }
> = {
  LIVE: {
    variant: 'default',
    colorClass: 'bg-emerald-700 border-emerald-700 text-emerald-50',
    short: 'Verified by Alt OCR',
    desc: 'At least one leg uses a fresh in-game Alt tooltip scan instead of hourly averages.',
  },
  SURGE: {
    variant: 'default',
    colorClass: 'bg-green-700 border-green-700 text-green-50',
    short: 'Vol ≥ 1.5× 24h avg',
    desc: 'Hourly volume is at least 1.5x higher than its 24h average — high active demand.',
  },
  SPIKE: {
    variant: 'secondary',
    colorClass: 'bg-sky-800 border-sky-800 text-sky-100',
    short: 'Price ≥ 2.2σ',
    desc: 'Recent price moved sharply vs 72h baseline; check the chart before buying inventory.',
  },
  DRYING: {
    variant: 'outline',
    colorClass: 'bg-amber-950 border-amber-700 text-amber-200',
    short: 'Vol ≤ 0.5× 24h avg',
    desc: 'Market volume is fading compared to 24h normal; fills may take longer.',
  },
  DUMP: {
    variant: 'destructive',
    colorClass: 'bg-red-800 border-red-800 text-red-100',
    short: 'Slope ≤ −8% / Drift ≤ −5%',
    desc: 'Falling knife warning: asset price is dropping quickly. High inventory risk.',
  },
  PERSIST: {
    variant: 'default',
    colorClass: 'bg-amber-600 border-amber-600 text-stone-950',
    short: 'Spread ≥ 3h',
    desc: 'Spread has remained profitable across at least 3 consecutive hourly snapshots.',
  },
  '<1u': {
    variant: 'outline',
    colorClass: 'bg-stone-800 border-amber-600 text-amber-300',
    short: 'Needs >1 whole unit',
    desc: 'At your current Bankroll, 1 unit of this item costs more than your budget or drops below 1 integer unit.',
  },
};

export function SignalLegend() {
  return (
    <Card font="normal" className="mx-1.5">
      <CardContent font="normal" className="px-4 py-2.5 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs">
        <span className="inline-flex items-center gap-1.5 retro text-[10px] text-[#e3c47a]">
          <Info className="h-3.5 w-3.5 shrink-0" /> SIGNALS:
        </span>
        {Object.entries(SIGNAL_META).map(([key, meta]) => (
          <Tooltip key={key}>
            <TooltipTrigger asChild>
              <span className="inline-flex items-center gap-2.5 text-[#c7b89e] cursor-help">
                <Badge
                  variant={meta.variant}
                  font="normal"
                  className={`text-[10px] font-bold px-2 py-0.5 ${meta.colorClass}`}
                >
                  {key}
                </Badge>
                <span>{meta.short}</span>
              </span>
            </TooltipTrigger>
            <TooltipContent font="normal" className="max-w-xs text-xs">
              <strong>{key}:</strong> {meta.desc}
            </TooltipContent>
          </Tooltip>
        ))}
      </CardContent>
    </Card>
  );
}
