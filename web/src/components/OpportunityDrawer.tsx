import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Lock,
  Radio,
  Unlock,
  X,
} from 'lucide-react';
import { Badge } from '@/components/ui/8bit/badge';
import { Button } from '@/components/ui/8bit/button';
import { Card, CardContent } from '@/components/ui/8bit/card';
import { Input } from '@/components/ui/8bit/input';
import { Label } from '@/components/ui/8bit/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/8bit/select';
import type { FlipClaim, FlipStrategy, Opportunity } from '../types';
import { PriceHistoryChart } from './PriceHistoryChart';

interface OpportunityDrawerProps {
  opportunity: Opportunity | null;
  claim: FlipClaim | null;
  currentUser: string;
  strategy: FlipStrategy;
  budgetDiv: number | null;
  onStrategyChange: (s: FlipStrategy) => void;
  onClose: () => void;
  onToggleClaim: (oppId: string) => void;
}

const STRATEGY_NAMES: Record<FlipStrategy, string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};

export function OpportunityDrawer({
  opportunity,
  claim,
  currentUser,
  strategy,
  budgetDiv,
  onStrategyChange,
  onClose,
  onToggleClaim,
}: OpportunityDrawerProps) {
  const [simSizeDiv, setSimSizeDiv] = useState<number>(
    budgetDiv && budgetDiv > 0 ? budgetDiv : opportunity?.deployable_cap_div || 20,
  );

  useEffect(() => {
    if (opportunity) {
      setSimSizeDiv(
        budgetDiv && budgetDiv > 0
          ? budgetDiv
          : Math.max(1, Number((opportunity.deployable_cap_div || 20).toFixed(2))),
      );
    }
  }, [opportunity?.opportunity_id, budgetDiv]);

  const simLegs = useMemo(() => {
    if (!opportunity) return [];
    let running = Math.max(0.01, Number.isFinite(simSizeDiv) ? simSizeDiv : 1);
    return opportunity.legs.map((leg, idx) => {
      const haveQty = running;
      const wantQty = haveQty * leg.effective_ratio;
      running = wantQty;
      const wholeWarning = haveQty < 1 - 1e-6 || wantQty < 1 - 1e-6;
      return {
        ...leg,
        step: idx + 1,
        haveQty,
        wantQty,
        wholeWarning,
      };
    });
  }, [opportunity, simSizeDiv]);

  if (!opportunity) return null;

  const isClaimedByMe =
    claim?.claimed_by?.toLowerCase() === currentUser.trim().toLowerCase();
  const estProfitSim = simSizeDiv * (opportunity.roi_pct / 100);
  const firstLeg = opportunity.legs[0];
  const anySubUnit = simLegs.some((l) => l.wholeWarning);
  const claimColor = claim?.claimed_by_color || '#fbbf24';

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/75 backdrop-blur-xs">
      <div className="h-full w-full max-w-2xl overflow-y-auto border-l-4 border-[#c8a96e] bg-[#120e0a] p-5 space-y-5 shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[#4a3922] pb-3">
          <div>
            <div className="flex flex-wrap items-center gap-3">
              <h2 className="retro text-xs leading-relaxed text-[#f4d78b]">
                {opportunity.path.join(' \u2192 ')}
              </h2>
              {opportunity.has_live_override && (
                <Badge
                  font="normal"
                  className="bg-emerald-800 border-emerald-700 text-emerald-100 text-[10px]"
                >
                  <Radio className="h-3 w-3 mr-1" /> {opportunity.live_leg_count} LIVE
                </Badge>
              )}
            </div>
            <p className="text-xs text-[#9c8d77] mt-1.5">
              {opportunity.kind.toUpperCase()} &bull; {opportunity.pricing_mode} &bull;{' '}
              Persistence {opportunity.persistence_hits}/{opportunity.persistence_window} (
              {opportunity.spread_trend}) &bull; Winrate {opportunity.trend_winrate_pct.toFixed(0)}%
            </p>
          </div>
          <Button type="button" font="normal" variant="outline" size="sm" onClick={onClose}>
            <X className="h-4 w-4" />
          </Button>
        </div>

        {/* Claim + Strategy + Trade Size Controls */}
        <Card font="normal" className="mx-1.5">
          <CardContent font="normal" className="grid grid-cols-1 sm:grid-cols-3 gap-4 p-4 text-xs">
            <div className="space-y-1.5">
              <Label font="normal" htmlFor="drawer-sim-size" className="text-xs text-[#9c8d77]">
                Trade Size (Div)
              </Label>
              <Input
                id="drawer-sim-size"
                font="normal"
                type="number"
                min="1"
                step="1"
                value={simSizeDiv}
                onChange={(e) => setSimSizeDiv(Math.max(0.1, Number(e.target.value) || 1))}
                className="w-full font-mono text-xs"
              />
            </div>

            <div className="space-y-1.5">
              <Label font="normal" htmlFor="drawer-strategy" className="text-xs text-[#9c8d77]">
                Flip Strategy
              </Label>
              <Select
                value={strategy}
                onValueChange={(v) => onStrategyChange(v as FlipStrategy)}
              >
                <SelectTrigger id="drawer-strategy" font="normal" className="w-full text-xs">
                  <SelectValue font="normal" />
                </SelectTrigger>
                <SelectContent font="normal">
                  {(Object.keys(STRATEGY_NAMES) as FlipStrategy[]).map((k) => (
                    <SelectItem key={k} value={k}>
                      {STRATEGY_NAMES[k]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <div className="flex flex-col justify-end">
              <Button
                type="button"
                font="normal"
                size="sm"
                variant={claim ? 'secondary' : 'default'}
                onClick={() => onToggleClaim(opportunity.opportunity_id)}
                style={claim ? { color: claimColor } : undefined}
              >
                {claim ? <Lock className="h-3.5 w-3.5" /> : <Unlock className="h-3.5 w-3.5" />}
                {claim
                  ? isClaimedByMe
                    ? 'Claimed by You'
                    : `Claimed: ${claim.claimed_by}`
                  : 'Claim Flip (15m)'}
              </Button>
            </div>
          </CardContent>
        </Card>

        {/* Summary KPIs */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-xs">
          <div className="rounded border-2 border-[#6e552c] bg-[#16120d] p-3">
            <div className="text-[#9c8d77]">ROI %</div>
            <div className="text-sm font-bold text-[#4ade80] font-mono mt-0.5">
              +{opportunity.roi_pct.toFixed(2)}%
            </div>
          </div>
          <div className="rounded border-2 border-[#6e552c] bg-[#16120d] p-3">
            <div className="text-[#9c8d77]">Est. Profit ({simSizeDiv} Div)</div>
            <div className="text-sm font-bold text-[#e3c47a] font-mono mt-0.5">
              +{estProfitSim.toFixed(2)} Div
            </div>
          </div>
          <div className="rounded border-2 border-[#6e552c] bg-[#16120d] p-3">
            <div className="text-[#9c8d77]">Safe Cap</div>
            <div className="text-sm font-bold text-[#ebe0cc] font-mono mt-0.5">
              {opportunity.max_safe_cap_div.toFixed(1)} Div/h
            </div>
          </div>
          <div className="rounded border-2 border-[#6e552c] bg-[#16120d] p-3">
            <div className="text-[#9c8d77]">Min Whole-Unit</div>
            <div className="text-sm font-bold text-[#ebe0cc] font-mono mt-0.5">
              {opportunity.min_budget_div > 0
                ? `${opportunity.min_budget_div.toFixed(2)} Div`
                : 'Any'}
            </div>
          </div>
        </div>

        {anySubUnit && (
          <div className="flex items-start gap-2 rounded border-2 border-[#fbbf24]/70 bg-[#2a1d0c] p-3 text-xs text-[#fde68a]">
            <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
            <span>
              At <strong>{simSizeDiv} Div</strong>, at least one hop drops below <strong>1 whole unit</strong>.
              Increase Trade Size above <strong>{opportunity.min_budget_div.toFixed(1)} Div</strong> or enable{' '}
              <strong>Budget Check</strong> to filter sub-unit routes.
            </span>
          </div>
        )}

        {/* Step-by-Step Route Legs */}
        <div className="space-y-2.5">
          <h3 className="retro text-[11px] text-[#e3c47a]">
            Route Execution Steps
          </h3>
          {simLegs.map((leg) => (
            <div
              key={`${leg.step}-${leg.have_id}-${leg.want_id}`}
              className={`rounded border-2 p-3 text-xs space-y-1.5 ${
                leg.source === 'LIVE'
                  ? 'border-[#4ade80]/50 bg-[#0e1a14]'
                  : 'border-[#4a3922] bg-[#1b150f]'
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 font-semibold text-[#ebe0cc]">
                  <span className="text-[#e3c47a]">Step {leg.step}:</span>
                  <span>{leg.have_name}</span>
                  <ArrowRight className="h-3.5 w-3.5 text-[#9c8d77]" />
                  <span>{leg.want_name}</span>
                </div>
                <div className="flex items-center gap-2">
                  {leg.source === 'LIVE' ? (
                    <Badge
                      font="normal"
                      className="bg-emerald-800 border-emerald-700 text-emerald-100 text-[10px]"
                    >
                      LIVE ({leg.live_submitted_by || 'OCR'} &bull; {leg.live_age_seconds ?? 0}s ago)
                    </Badge>
                  ) : (
                    <Badge font="normal" variant="outline" className="text-[10px]">
                      HOURLY EST
                    </Badge>
                  )}
                </div>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[#c7b89e]">
                <span>
                  {leg.haveQty.toFixed(2)} {leg.have_name} &rarr;{' '}
                  <strong className="text-[#ebe0cc]">{leg.wantQty.toFixed(2)}</strong> {leg.want_name}
                </span>
                <span>
                  Rate: {leg.effective_ratio.toPrecision(4)} &bull; Fill: {leg.fillable_pct.toFixed(0)}%
                </span>
              </div>
            </div>
          ))}
        </div>

        {/* Price History Chart */}
        {firstLeg && (
          <PriceHistoryChart haveName={firstLeg.have_name} wantName={firstLeg.want_name} />
        )}
      </div>
    </div>
  );
}
