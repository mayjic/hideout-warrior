import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  ArrowRightLeft,
  Lock,
  Radio,
  Unlock,
  X,
} from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import type { BudgetCurrency, FlipClaim, FlipStrategy, Opportunity } from '../types';
import { PriceHistoryChart } from './PriceHistoryChart';

interface OpportunityDrawerProps {
  opportunity: Opportunity | null;
  claim: FlipClaim | null;
  currentUser: string;
  league?: string;
  strategy: FlipStrategy;
  budgetDiv: number | null;
  budgetCurrency: BudgetCurrency;
  divineToExalt: number;
  chaosToExalt: number;
  divineToExalt24h?: number | null;
  chaosToExalt24h?: number | null;
  onStrategyChange: (s: FlipStrategy) => void;
  onClose: () => void;
  onToggleClaim: (oppId: string) => void;
}

const CURRENCY_META: Record<BudgetCurrency, { label: string; short: string }> = {
  exalt: { label: 'Exalted Orb', short: 'Ex' },
  chaos: { label: 'Chaos Orb', short: 'Chaos' },
  divine: { label: 'Divine Orb', short: 'Div' },
};

const STRATEGY_NAMES: Record<FlipStrategy, string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};

function detectAnchor(name: string): BudgetCurrency | null {
  const low = name.trim().toLowerCase();
  if (!low) return null;
  if (low.includes('divine') || low === 'div') return 'divine';
  if (low.includes('chaos')) return 'chaos';
  if (low.includes('exalt')) return 'exalt';
  return null;
}

export function OpportunityDrawer({
  opportunity,
  claim,
  currentUser,
  league,
  strategy,
  budgetDiv,
  budgetCurrency,
  divineToExalt,
  chaosToExalt,
  divineToExalt24h,
  chaosToExalt24h,
  onStrategyChange,
  onClose,
  onToggleClaim,
}: OpportunityDrawerProps) {
  const divRate = divineToExalt > 0 ? divineToExalt : 100;
  const chaosRate = chaosToExalt > 0 ? chaosToExalt : 4;

  const toCurrencyUnits = (divAmt: number): number => {
    if (budgetCurrency === 'exalt') return divAmt * divRate;
    if (budgetCurrency === 'chaos') return divAmt * (divRate / Math.max(0.01, chaosRate));
    return divAmt;
  };

  const toDivUnits = (amt: number): number => {
    if (budgetCurrency === 'exalt') return amt / Math.max(1, divRate);
    if (budgetCurrency === 'chaos') return amt / Math.max(0.01, divRate / Math.max(0.01, chaosRate));
    return amt;
  };

  const anchorExalt = (cur: BudgetCurrency, use24h = false): number => {
    if (cur === 'divine') return use24h && divineToExalt24h ? divineToExalt24h : divRate;
    if (cur === 'chaos') return use24h && chaosToExalt24h ? chaosToExalt24h : chaosRate;
    return 1;
  };

  const defaultSimAmount = () => {
    const baseDiv = budgetDiv && budgetDiv > 0 ? budgetDiv : opportunity?.deployable_cap_div || 1;
    const raw = toCurrencyUnits(baseDiv);
    return Math.max(1, Math.round(raw));
  };

  const [simSizeUnits, setSimSizeUnits] = useState<number>(defaultSimAmount);

  useEffect(() => {
    if (opportunity) {
      setSimSizeUnits(defaultSimAmount());
    }
  }, [opportunity?.opportunity_id, budgetDiv, budgetCurrency]);

  const simSizeDiv = toDivUnits(simSizeUnits);
  const cMeta = CURRENCY_META[budgetCurrency];

  const { step0, simLegs, minRequiredStart, anySubUnit } = useMemo(() => {
    if (!opportunity || opportunity.legs.length === 0) {
      return { step0: null, simLegs: [], minRequiredStart: 1, anySubUnit: false };
    }

    const first = opportunity.legs[0];
    const startAnchor = detectAnchor(first.have_name);
    const budgetInt = Math.max(1, Math.floor(Number.isFinite(simSizeUnits) ? simSizeUnits : 1));

    let startAmtInt = budgetInt;
    let step0Info: {
      fromQty: number;
      fromName: string;
      toQty: number;
      toName: string;
      rate: number;
      avg24h: number | null;
    } | null = null;

    if (startAnchor && startAnchor !== budgetCurrency) {
      const rate = anchorExalt(budgetCurrency) / Math.max(1e-9, anchorExalt(startAnchor));
      const rate24h =
        divineToExalt24h || chaosToExalt24h
          ? anchorExalt(budgetCurrency, true) / Math.max(1e-9, anchorExalt(startAnchor, true))
          : null;
      const converted = Math.floor(budgetInt * rate + 1e-9);
      startAmtInt = converted;
      step0Info = {
        fromQty: budgetInt,
        fromName: CURRENCY_META[budgetCurrency].label,
        toQty: converted,
        toName: first.have_name,
        rate,
        avg24h: rate24h,
      };
    }

    // 2-leg spread: solve for exact whole integer item units and whole quote integers
    if (opportunity.legs.length === 2) {
      const leg0 = opportunity.legs[0];
      const leg1 = opportunity.legs[1];
      const wholeItems = Math.floor(startAmtInt * leg0.effective_ratio + 1e-9);
      const minNeed = Math.max(1, Math.ceil(1 / Math.max(1e-9, leg0.effective_ratio)));

      if (wholeItems >= 1) {
        const buyQuoteInt = Math.min(
          startAmtInt,
          Math.max(1, Math.round(wholeItems / Math.max(1e-9, leg0.effective_ratio))),
        );
        const sellQuoteInt = Math.max(1, Math.round(wholeItems * leg1.effective_ratio));
        return {
          step0: step0Info,
          minRequiredStart: minNeed,
          anySubUnit: false,
          simLegs: [
            { ...leg0, step: 1, haveQty: buyQuoteInt, wantQty: wholeItems, wholeWarning: false },
            { ...leg1, step: 2, haveQty: wholeItems, wantQty: sellQuoteInt, wholeWarning: false },
          ],
        };
      }

      // Budget cannot buy 1 whole unit: show 1-unit integer minimum preview + warning
      const minSellInt = Math.max(1, Math.round(1 * leg1.effective_ratio));
      return {
        step0: step0Info,
        minRequiredStart: minNeed,
        anySubUnit: true,
        simLegs: [
          { ...leg0, step: 1, haveQty: minNeed, wantQty: 1, wholeWarning: true },
          { ...leg1, step: 2, haveQty: 1, wantQty: minSellInt, wholeWarning: true },
        ],
      };
    }

    // Multi-hop (>2 legs): snap each step to whole integers
    let running = startAmtInt;
    let subUnit = running < 1;
    const legsOut = opportunity.legs.map((leg, idx) => {
      const haveQty = Math.max(0, Math.floor(running + 1e-9));
      const wantQty = Math.max(0, Math.floor(haveQty * leg.effective_ratio + 1e-9));
      running = wantQty;
      const wholeWarning = haveQty < 1 || wantQty < 1;
      if (wholeWarning) subUnit = true;
      return {
        ...leg,
        step: idx + 1,
        haveQty,
        wantQty,
        wholeWarning,
      };
    });

    return {
      step0: step0Info,
      minRequiredStart: Math.max(1, Math.ceil(1 / Math.max(1e-9, first.effective_ratio))),
      anySubUnit: subUnit,
      simLegs: legsOut,
    };
  }, [opportunity, simSizeUnits, budgetCurrency, divRate, chaosRate, divineToExalt24h, chaosToExalt24h]);

  if (!opportunity) return null;

  const isClaimedByMe =
    claim?.claimed_by?.toLowerCase() === currentUser.trim().toLowerCase();
  const estProfitSimUnits = simSizeUnits * (opportunity.roi_pct / 100);
  const estProfitSimDiv = simSizeDiv * (opportunity.roi_pct / 100);
  const firstLeg = opportunity.legs[0];
  const claimColor = claim?.claimed_by_color || '#fbbf24';

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/75 backdrop-blur-xs">
      <div className="h-full w-full max-w-2xl overflow-y-auto border-l-4 border-[var(--obsidian-rim)] bg-[var(--bg-base)] p-6 space-y-5 shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[var(--obsidian-rim)] pb-3.5">
          <div>
            <div className="flex flex-wrap items-center gap-3">
              <h2 className="font-display text-base leading-snug text-[var(--accent-bright)]">
                {opportunity.path.join(' \u2192 ')}
              </h2>
              {opportunity.has_live_override && (
                <Badge variant="success">
                  <Radio className="h-3 w-3" /> {opportunity.live_leg_count} LIVE
                </Badge>
              )}
            </div>
            <p className="text-xs text-[var(--text-secondary)] mt-1">
              {opportunity.kind.toUpperCase()} &bull; {opportunity.pricing_mode} &bull;{' '}
              Persistence {opportunity.persistence_hits}/{opportunity.persistence_window} (
              {opportunity.spread_trend}) &bull; Winrate {opportunity.trend_winrate_pct.toFixed(0)}%
            </p>
          </div>
          <Button type="button" variant="outline" size="icon" onClick={onClose}>
            <X className="h-4 w-4" />
          </Button>
        </div>

        {/* Claim + Strategy + Trade Size Controls */}
        <Card gem="none">
          <CardContent className="grid grid-cols-1 sm:grid-cols-3 gap-4 p-5">
            <div className="space-y-1.5">
              <Label htmlFor="drawer-sim-size">Trade Size ({cMeta.short})</Label>
              <Input
                id="drawer-sim-size"
                type="number"
                min="1"
                step="1"
                value={simSizeUnits}
                onChange={(e) => setSimSizeUnits(Math.max(1, Math.round(Number(e.target.value) || 1)))}
                className="font-mono"
              />
            </div>

            <div className="space-y-1.5">
              <Label htmlFor="drawer-strategy">Flip Strategy</Label>
              <Select
                value={strategy}
                onValueChange={(v) => onStrategyChange(v as FlipStrategy)}
              >
                <SelectTrigger id="drawer-strategy">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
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
                variant={claim ? 'secondary' : 'primary'}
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
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">ROI %</div>
            <div className="text-sm font-bold text-[var(--green)] font-mono mt-1">
              +{opportunity.roi_pct.toFixed(1)}%
            </div>
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">
              Est. Profit ({simSizeUnits} {cMeta.short})
            </div>
            <div className="text-sm font-bold text-[var(--accent-bright)] font-mono mt-1">
              +{budgetCurrency === 'divine' ? estProfitSimUnits.toFixed(2) : estProfitSimUnits.toFixed(1)} {cMeta.short}
            </div>
            {budgetCurrency !== 'divine' && (
              <div className="text-[11px] text-[var(--text-muted)] font-mono mt-0.5">
                (~{estProfitSimDiv.toFixed(2)} Div)
              </div>
            )}
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">Speed / Vol</div>
            <div className="text-sm font-bold text-[var(--text-primary)] font-mono mt-1">
              {opportunity.speed_label || 'MED'} ({opportunity.max_safe_cap_div.toFixed(0)} D/h)
            </div>
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">Safety</div>
            <div className="text-sm font-bold text-[var(--text-primary)] font-mono mt-1">
              {opportunity.safety_grade || 'CAUTION'}
            </div>
            {opportunity.safety_reason && (
              <div className="text-[11px] text-[var(--text-secondary)] mt-1 leading-snug">
                {opportunity.safety_reason}
              </div>
            )}
          </div>
        </div>

        {anySubUnit && (
          <div className="flex items-start gap-2.5 rounded-[7px] border border-amber-500/50 bg-amber-950/35 p-3 text-xs leading-relaxed text-amber-200">
            <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
            <span>
              At <strong>{simSizeUnits} {cMeta.short}</strong>, you cannot buy 1 whole unit of{' '}
              <strong>{firstLeg?.want_name}</strong>. You need at least{' '}
              <strong>{minRequiredStart} {firstLeg?.have_name}</strong> (showing 1-unit minimum below).
            </span>
          </div>
        )}

        {/* Step-by-Step Route Legs (with Step 0 Auto-Converter) */}
        <div className="space-y-2.5">
          <h3 className="font-display text-sm text-[var(--silver-bright)]">
            Route Execution Steps (Whole Integers)
          </h3>

          {step0 && (
            <div className="rounded-[7px] border border-sky-400/40 bg-sky-950/25 p-3.5 text-xs space-y-1.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 font-semibold text-sky-200">
                  <ArrowRightLeft className="h-3.5 w-3.5 text-sky-300" />
                  <span>Step 0 (Auto-Convert Budget):</span>
                  <span>{step0.fromName}</span>
                  <ArrowRight className="h-3.5 w-3.5 text-[var(--text-muted)]" />
                  <span>{step0.toName}</span>
                </div>
                <Badge variant="info">BRIDGE</Badge>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-xs text-[var(--text-secondary)]">
                <span>
                  Put <strong className="text-[var(--text-primary)]">{step0.fromQty} {step0.fromName}</strong> in I HAVE &rarr; Get{' '}
                  <strong className="text-sky-300">{step0.toQty} {step0.toName}</strong> in I WANT
                </span>
                <span>
                  Rate: 1:{step0.rate.toFixed(2)}
                  {step0.avg24h ? ` • 24h avg 1:${step0.avg24h.toFixed(2)}` : ''}
                </span>
              </div>
            </div>
          )}

          {simLegs.map((leg) => (
            <div
              key={`${leg.step}-${leg.have_id}-${leg.want_id}`}
              className={`rounded-[7px] border p-3.5 text-xs space-y-1.5 ${
                leg.source === 'LIVE'
                  ? 'border-[var(--green-border)] bg-emerald-950/25'
                  : 'border-[var(--obsidian-rim)] bg-[var(--obsidian-mid)]'
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]">
                  <span className="text-[var(--accent-bright)]">Step {leg.step}:</span>
                  <span>{leg.have_name}</span>
                  <ArrowRight className="h-3.5 w-3.5 text-[var(--text-muted)]" />
                  <span>{leg.want_name}</span>
                </div>
                <div>
                  {leg.source === 'LIVE' ? (
                    <Badge variant="success">
                      LIVE ({leg.live_submitted_by || 'OCR'} &bull; {leg.live_age_seconds ?? 0}s ago)
                    </Badge>
                  ) : (
                    <Badge variant="outline">HOURLY EST</Badge>
                  )}
                </div>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-xs text-[var(--text-secondary)]">
                <span>
                  Put <strong className="text-[var(--text-primary)]">{leg.haveQty} {leg.have_name}</strong> in I HAVE &rarr; Get{' '}
                  <strong className="text-[var(--green)]">{leg.wantQty} {leg.want_name}</strong> in I WANT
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
          <PriceHistoryChart
            haveName={firstLeg.have_name}
            wantName={firstLeg.want_name}
            league={league}
          />
        )}
      </div>
    </div>
  );
}
