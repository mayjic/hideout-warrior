import { Info } from 'lucide-react';
import { Badge, type BadgeProps } from '@/components/ui/badge';
import { Card, CardContent } from '@/components/ui/card';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';

export const SIGNAL_META: Record<
  string,
  {
    variant: NonNullable<BadgeProps['variant']>;
    short: string;
    desc: string;
  }
> = {
  LIVE: {
    variant: 'success',
    short: 'Verified by Alt OCR',
    desc: 'At least one leg uses a fresh in-game Alt tooltip scan instead of hourly averages.',
  },
  SURGE: {
    variant: 'success',
    short: 'Vol >= 1.5x 24h avg',
    desc: 'Hourly volume is at least 1.5x higher than its 24h average — high active demand.',
  },
  SPIKE: {
    variant: 'info',
    short: 'Price >= 2.2σ',
    desc: 'Recent price moved sharply vs 72h baseline; check the chart before buying inventory.',
  },
  DRYING: {
    variant: 'accent',
    short: 'Vol <= 0.5x 24h avg',
    desc: 'Market volume is fading compared to 24h normal; fills may take longer.',
  },
  DUMP: {
    variant: 'destructive',
    short: 'Slope <= -8% / Drift <= -5%',
    desc: 'Falling knife warning: asset price is dropping quickly. High inventory risk.',
  },
  PERSIST: {
    variant: 'default',
    short: 'Spread >= 3h',
    desc: 'Spread has remained profitable across at least 3 consecutive hourly snapshots.',
  },
  '<1u': {
    variant: 'accent',
    short: 'Needs >1 whole unit',
    desc: 'At your current Bankroll, 1 unit of this item costs more than your budget or drops below 1 integer unit.',
  },
};

export function SignalLegend() {
  return (
    <Card gem="none">
      <CardContent className="px-5 py-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs">
        <span className="inline-flex items-center gap-1.5 font-display text-xs tracking-wider text-[var(--accent-bright)]">
          <Info className="h-3.5 w-3.5 shrink-0" /> SIGNALS:
        </span>
        {Object.entries(SIGNAL_META).map(([key, meta]) => (
          <Tooltip key={key}>
            <TooltipTrigger asChild>
              <span className="inline-flex items-center gap-2 text-[var(--text-secondary)] cursor-help">
                <Badge variant={meta.variant} className="text-[10px]">
                  {key}
                </Badge>
                <span>{meta.short}</span>
              </span>
            </TooltipTrigger>
            <TooltipContent className="max-w-xs text-xs">
              <strong>{key}:</strong> {meta.desc}
            </TooltipContent>
          </Tooltip>
        ))}
      </CardContent>
    </Card>
  );
}
